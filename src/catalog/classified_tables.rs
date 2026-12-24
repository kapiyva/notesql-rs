mod column_shape;
mod junction_table;
mod note_table;
mod reference_column;

pub(super) use junction_table::JunctionTable;
pub(super) use note_table::NoteTable;

use self::column_shape::{ColumnShape, Nullability};
use self::reference_column::ReferenceTarget;
use super::raw_table::{RawColumn, RawTable, RawTables};
use super::{ColumnName, TableName};

const NOTE_COLUMNS: &[ColumnShape] = &[
    ColumnShape::new("title", Nullability::Any),
    ColumnShape::new("body", Nullability::NotNull),
    ColumnShape::new("created_at", Nullability::NotNull),
    ColumnShape::new("updated_at", Nullability::NotNull),
];

const CHOICE_COLUMNS: &[ColumnShape] = &[ColumnShape::new("label", Nullability::NotNull)];

pub(super) struct ClassifiedTables {
    pub(super) notes: Vec<NoteTable>,
    pub(super) choices: Vec<TableName>,
    pub(super) junctions: Vec<JunctionTable>,
}

impl ClassifiedTables {
    pub(super) fn new(RawTables(tables): RawTables) -> Self {
        let (notes, choices, others) = {
            let (notes, rest): (Vec<_>, Vec<_>) = tables
                .into_iter()
                .partition(|t| matches_shape(t, NOTE_COLUMNS));
            let (choices, others): (Vec<_>, Vec<_>) = rest
                .into_iter()
                .partition(|t| matches_shape(t, CHOICE_COLUMNS));
            (notes, choices, others)
        };
        let targets: Vec<ReferenceTarget> = names(&notes)
            .map(ReferenceTarget::Note)
            .chain(names(&choices).map(ReferenceTarget::Choice))
            .collect();
        Self {
            notes: notes
                .into_iter()
                .map(|t| NoteTable::from_raw(t, &targets))
                .collect(),
            choices: choices.into_iter().map(|t| t.name).collect(),
            junctions: others
                .into_iter()
                .filter_map(|t| JunctionTable::from_raw(t, &targets))
                .collect(),
        }
    }
}

pub(super) fn is_required_note_column(name: &ColumnName) -> bool {
    *name == ColumnName::new("id")
        || NOTE_COLUMNS
            .iter()
            .any(|c| *name == ColumnName::new(c.name))
}

fn names(tables: &[RawTable]) -> impl Iterator<Item = TableName> {
    tables.iter().map(|t| t.name.clone())
}

fn matches_shape(table: &RawTable, columns: &[ColumnShape]) -> bool {
    has_not_null_text_id_primary_key(table) && columns.iter().all(|c| has_column(table, c))
}

fn has_not_null_text_id_primary_key(table: &RawTable) -> bool {
    let mut keys = table.columns.iter().filter(|c| c.pk_position > 0);
    match (keys.next(), keys.next()) {
        (Some(key), None) => key.name == ColumnName::new("id") && is_text(key) && key.not_null,
        _ => false,
    }
}

fn has_column(table: &RawTable, shape: &ColumnShape) -> bool {
    let name = ColumnName::new(shape.name);
    table.columns.iter().any(|c| {
        c.name == name
            && is_text(c)
            && match shape.nullability {
                Nullability::Any => true,
                Nullability::NotNull => c.not_null,
            }
    })
}

fn is_text(column: &RawColumn) -> bool {
    column.declared_type.eq_ignore_ascii_case("TEXT")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::raw_table::test_support::{
        choice, choice_columns, column, junction, note, note_columns, other_table, table,
    };

    fn find_column<'a>(columns: &'a mut [RawColumn], name: &str) -> &'a mut RawColumn {
        let name = ColumnName::new(name);
        columns.iter_mut().find(|c| c.name == name).unwrap()
    }

    fn note_names(classified: &ClassifiedTables) -> Vec<&str> {
        classified.notes.iter().map(|t| t.name.as_str()).collect()
    }

    fn choice_names(classified: &ClassifiedTables) -> Vec<&str> {
        classified.choices.iter().map(|t| t.as_str()).collect()
    }

    #[test]
    fn classifies_note_and_choice_in_given_order() {
        let classified = ClassifiedTables::new(RawTables(vec![
            table("b_note", note_columns(), Vec::new()),
            table("z_choice", choice_columns(), Vec::new()),
            table("a_note", note_columns(), Vec::new()),
            table("c_choice", choice_columns(), Vec::new()),
        ]));
        assert_eq!(note_names(&classified), ["b_note", "a_note"]);
        assert_eq!(choice_names(&classified), ["z_choice", "c_choice"]);
        assert!(classified.junctions.is_empty());
    }

    #[test]
    fn extra_columns_and_lowercase_types_are_allowed() {
        let mut columns = note_columns();
        columns.push(column("extra", "INTEGER", false, 0));
        for c in &mut columns {
            c.declared_type = c.declared_type.to_lowercase();
        }
        let classified = ClassifiedTables::new(RawTables(vec![table("n", columns, Vec::new())]));
        assert_eq!(note_names(&classified), ["n"]);
    }

    #[test]
    fn table_matching_both_shapes_is_note_only() {
        let mut columns = note_columns();
        columns.push(column("label", "TEXT", true, 0));
        let classified = ClassifiedTables::new(RawTables(vec![table("both", columns, Vec::new())]));
        assert_eq!(note_names(&classified), ["both"]);
        assert!(classified.choices.is_empty());
    }

    #[test]
    fn nullable_label_is_not_choice() {
        let classified = ClassifiedTables::new(RawTables(vec![table(
            "t",
            vec![
                column("id", "TEXT", true, 1),
                column("label", "TEXT", false, 0),
            ],
            Vec::new(),
        )]));
        assert!(classified.choices.is_empty());
    }

    #[test]
    fn nullable_id_is_neither_note_nor_choice() {
        let mut note = note_columns();
        find_column(&mut note, "id").not_null = false;
        let mut choice = choice_columns();
        find_column(&mut choice, "id").not_null = false;
        let classified = ClassifiedTables::new(RawTables(vec![
            table("n", note, Vec::new()),
            table("c", choice, Vec::new()),
        ]));
        assert!(classified.notes.is_empty());
        assert!(classified.choices.is_empty());
    }

    #[test]
    fn composite_or_non_text_primary_key_is_rejected() {
        let composite = vec![
            column("id", "TEXT", true, 1),
            column("other", "TEXT", false, 2),
            column("label", "TEXT", true, 0),
        ];
        let integer = vec![
            column("id", "INTEGER", true, 1),
            column("label", "TEXT", true, 0),
        ];
        let wrong_name = vec![
            column("key", "TEXT", true, 1),
            column("label", "TEXT", true, 0),
        ];
        let classified = ClassifiedTables::new(RawTables(vec![
            table("a", composite, Vec::new()),
            table("b", integer, Vec::new()),
            table("c", wrong_name, Vec::new()),
        ]));
        assert!(classified.choices.is_empty());
    }

    #[test]
    fn column_names_ignore_ascii_case() {
        let mut columns = choice_columns();
        find_column(&mut columns, "id").name = ColumnName::new("Id");
        find_column(&mut columns, "label").name = ColumnName::new("Label");
        let classified = ClassifiedTables::new(RawTables(vec![table("t", columns, Vec::new())]));
        assert_eq!(choice_names(&classified), ["t"]);
    }

    #[test]
    fn note_with_mixed_case_fixed_columns_has_no_extra_properties() {
        let columns = vec![
            column("ID", "TEXT", true, 1),
            column("Title", "TEXT", false, 0),
            column("BODY", "TEXT", true, 0),
            column("Created_At", "TEXT", true, 0),
            column("Updated_At", "TEXT", true, 0),
        ];
        let classified = ClassifiedTables::new(RawTables(vec![table("t", columns, Vec::new())]));
        assert_eq!(note_names(&classified), ["t"]);
        assert!(classified.notes[0].properties.is_empty());
    }

    #[test]
    fn note_missing_required_column_is_rejected() {
        for name in ["title", "body", "created_at", "updated_at"] {
            let mut columns = note_columns();
            let name = ColumnName::new(name);
            columns.retain(|c| c.name != name);
            let classified =
                ClassifiedTables::new(RawTables(vec![table("t", columns, Vec::new())]));
            assert!(classified.notes.is_empty(), "missing {name}");
        }
    }

    #[test]
    fn note_requires_not_null_body_and_timestamps() {
        for name in ["body", "created_at", "updated_at"] {
            let mut columns = note_columns();
            find_column(&mut columns, name).not_null = false;
            let classified =
                ClassifiedTables::new(RawTables(vec![table("t", columns, Vec::new())]));
            assert!(classified.notes.is_empty(), "nullable {name}");
        }
    }

    #[test]
    fn note_body_must_be_declared_text() {
        for ty in ["INTEGER", ""] {
            let mut columns = note_columns();
            find_column(&mut columns, "body").declared_type = ty.into();
            let classified =
                ClassifiedTables::new(RawTables(vec![table("t", columns, Vec::new())]));
            assert!(classified.notes.is_empty(), "body type {ty:?}");
        }
    }

    #[test]
    fn choice_requires_text_label() {
        let classified = ClassifiedTables::new(RawTables(vec![table(
            "t",
            vec![
                column("id", "TEXT", true, 1),
                column("label", "INTEGER", true, 0),
            ],
            Vec::new(),
        )]));
        assert!(classified.choices.is_empty());
    }

    #[test]
    fn choice_requires_primary_key() {
        let classified = ClassifiedTables::new(RawTables(vec![table(
            "t",
            vec![
                column("id", "TEXT", true, 0),
                column("label", "TEXT", true, 0),
            ],
            Vec::new(),
        )]));
        assert!(classified.choices.is_empty());
    }

    #[test]
    fn table_with_two_references_ends_up_in_junctions() {
        let classified = ClassifiedTables::new(RawTables(vec![
            note("task", &[], Vec::new()),
            choice("tag"),
            junction("task_tag", ("task", "task"), ("tag", "tag")),
        ]));
        assert_eq!(classified.junctions.len(), 1);
        assert_eq!(note_names(&classified), ["task"]);
        assert_eq!(choice_names(&classified), ["tag"]);
    }

    #[test]
    fn unrelated_table_ends_up_nowhere() {
        let classified = ClassifiedTables::new(RawTables(vec![
            note("task", &[], Vec::new()),
            other_table("memo", &["a", "b"], Vec::new()),
        ]));
        assert_eq!(note_names(&classified), ["task"]);
        assert!(classified.choices.is_empty());
        assert!(classified.junctions.is_empty());
    }
}
