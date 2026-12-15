use super::column_shape::{ColumnShape, Nullability};
use super::raw_table::{RawColumn, RawTable};
use super::{Catalog, ChoiceTableName, NoteTableName};

const NOTE_COLUMNS: &[ColumnShape] = &[
    ColumnShape::new("title", Nullability::Any),
    ColumnShape::new("body", Nullability::NotNull),
    ColumnShape::new("created_at", Nullability::NotNull),
    ColumnShape::new("updated_at", Nullability::NotNull),
];

const CHOICE_COLUMNS: &[ColumnShape] = &[ColumnShape::new("label", Nullability::NotNull)];

pub(super) fn classify(mut tables: Vec<RawTable>) -> Catalog {
    tables.sort_by(|a, b| a.name.cmp(&b.name));
    let mut note_tables = Vec::new();
    let mut choice_tables = Vec::new();
    for table in tables {
        if is_note_table(&table) {
            note_tables.push(NoteTableName::new(table.name));
        } else if is_choice_table(&table) {
            choice_tables.push(ChoiceTableName::new(table.name));
        }
    }
    Catalog {
        note_tables,
        choice_tables,
    }
}

fn is_note_table(table: &RawTable) -> bool {
    matches_shape(table, NOTE_COLUMNS)
}

fn is_choice_table(table: &RawTable) -> bool {
    matches_shape(table, CHOICE_COLUMNS)
}

fn matches_shape(table: &RawTable, columns: &[ColumnShape]) -> bool {
    has_text_id_primary_key(table) && columns.iter().all(|c| has_column(table, c))
}

fn has_text_id_primary_key(table: &RawTable) -> bool {
    let mut keys = table.columns.iter().filter(|c| c.pk_position > 0);
    match (keys.next(), keys.next()) {
        (Some(key), None) => key.name == "id" && is_text(key),
        _ => false,
    }
}

fn has_column(table: &RawTable, shape: &ColumnShape) -> bool {
    table.columns.iter().any(|c| {
        c.name == shape.name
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

    fn col(name: &str, ty: &str, not_null: bool, pk: i64) -> RawColumn {
        RawColumn {
            name: name.into(),
            declared_type: ty.into(),
            not_null,
            pk_position: pk,
        }
    }

    fn table(name: &str, columns: Vec<RawColumn>) -> RawTable {
        RawTable {
            name: name.into(),
            columns,
        }
    }

    fn note_columns() -> Vec<RawColumn> {
        vec![
            col("id", "TEXT", false, 1),
            col("title", "TEXT", false, 0),
            col("body", "TEXT", true, 0),
            col("created_at", "TEXT", true, 0),
            col("updated_at", "TEXT", true, 0),
        ]
    }

    fn choice_columns() -> Vec<RawColumn> {
        vec![col("id", "TEXT", false, 1), col("label", "TEXT", true, 0)]
    }

    fn column<'a>(columns: &'a mut [RawColumn], name: &str) -> &'a mut RawColumn {
        columns.iter_mut().find(|c| c.name == name).unwrap()
    }

    fn notes(catalog: &Catalog) -> Vec<&str> {
        catalog.note_tables().iter().map(|t| t.as_str()).collect()
    }

    fn choices(catalog: &Catalog) -> Vec<&str> {
        catalog.choice_tables().iter().map(|t| t.as_str()).collect()
    }

    #[test]
    fn classifies_note_and_choice_sorted_by_name() {
        let catalog = classify(vec![
            table("b_note", note_columns()),
            table("z_choice", choice_columns()),
            table("a_note", note_columns()),
            table("c_choice", choice_columns()),
        ]);
        assert_eq!(notes(&catalog), ["a_note", "b_note"]);
        assert_eq!(choices(&catalog), ["c_choice", "z_choice"]);
    }

    #[test]
    fn extra_columns_and_lowercase_types_are_allowed() {
        let mut columns = note_columns();
        columns.push(col("extra", "INTEGER", false, 0));
        for c in &mut columns {
            c.declared_type = c.declared_type.to_lowercase();
        }
        let catalog = classify(vec![table("n", columns)]);
        assert_eq!(notes(&catalog), ["n"]);
    }

    #[test]
    fn table_matching_both_shapes_is_note_only() {
        let mut columns = note_columns();
        columns.push(col("label", "TEXT", true, 0));
        let catalog = classify(vec![table("both", columns)]);
        assert_eq!(notes(&catalog), ["both"]);
        assert!(catalog.choice_tables().is_empty());
    }

    #[test]
    fn nullable_label_is_not_choice() {
        let catalog = classify(vec![table(
            "t",
            vec![col("id", "TEXT", false, 1), col("label", "TEXT", false, 0)],
        )]);
        assert!(catalog.choice_tables().is_empty());
    }

    #[test]
    fn composite_or_non_text_primary_key_is_rejected() {
        let composite = vec![
            col("id", "TEXT", false, 1),
            col("other", "TEXT", false, 2),
            col("label", "TEXT", true, 0),
        ];
        let integer = vec![
            col("id", "INTEGER", false, 1),
            col("label", "TEXT", true, 0),
        ];
        let wrong_name = vec![col("key", "TEXT", false, 1), col("label", "TEXT", true, 0)];
        let catalog = classify(vec![
            table("a", composite),
            table("b", integer),
            table("c", wrong_name),
        ]);
        assert!(catalog.choice_tables().is_empty());
    }

    #[test]
    fn column_names_are_case_sensitive() {
        let mut columns = choice_columns();
        column(&mut columns, "label").name = "Label".into();
        let catalog = classify(vec![table("t", columns)]);
        assert!(catalog.choice_tables().is_empty());
    }

    #[test]
    fn note_missing_required_column_is_rejected() {
        for name in ["title", "body", "created_at", "updated_at"] {
            let mut columns = note_columns();
            columns.retain(|c| c.name != name);
            let catalog = classify(vec![table("t", columns)]);
            assert!(catalog.note_tables().is_empty(), "missing {name}");
        }
    }

    #[test]
    fn note_requires_not_null_body_and_timestamps() {
        for name in ["body", "created_at", "updated_at"] {
            let mut columns = note_columns();
            column(&mut columns, name).not_null = false;
            let catalog = classify(vec![table("t", columns)]);
            assert!(catalog.note_tables().is_empty(), "nullable {name}");
        }
    }

    #[test]
    fn note_body_must_be_declared_text() {
        for ty in ["INTEGER", ""] {
            let mut columns = note_columns();
            column(&mut columns, "body").declared_type = ty.into();
            let catalog = classify(vec![table("t", columns)]);
            assert!(catalog.note_tables().is_empty(), "body type {ty:?}");
        }
    }

    #[test]
    fn choice_requires_text_label() {
        let catalog = classify(vec![table(
            "t",
            vec![
                col("id", "TEXT", false, 1),
                col("label", "INTEGER", true, 0),
            ],
        )]);
        assert!(catalog.choice_tables().is_empty());
    }

    #[test]
    fn choice_requires_primary_key() {
        let catalog = classify(vec![table(
            "t",
            vec![col("id", "TEXT", false, 0), col("label", "TEXT", true, 0)],
        )]);
        assert!(catalog.choice_tables().is_empty());
    }
}
