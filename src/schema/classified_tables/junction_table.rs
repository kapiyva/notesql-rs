use super::reference_column::{ReferenceColumn, ReferenceTarget, find_reference_target};
use crate::schema::raw_table::{RawColumn, RawTable};
use crate::schema::{Cardinality, ColumnName, JUNCTION_OWNER_COLUMN, PropertySchema, TableName};

pub(in crate::schema) struct JunctionTable {
    name: TableName,
    owner_table: TableName,
    property: ReferenceColumn,
}

impl JunctionTable {
    pub(super) fn from_raw(table: RawTable, targets: &[ReferenceTarget]) -> Option<Self> {
        let name = table.name;
        let (owner, property) = {
            let to_reference_column = |column: RawColumn| {
                let target = find_reference_target(&column, targets)?;
                Some(ReferenceColumn {
                    name: column.name,
                    target,
                })
            };
            let references: Vec<_> = table
                .columns
                .into_iter()
                .filter_map(to_reference_column)
                .collect();
            let [first, second]: [ReferenceColumn; 2] = references.try_into().ok()?;
            let owner_name = ColumnName::new(JUNCTION_OWNER_COLUMN);
            if first.name == owner_name {
                (first, second)
            } else if second.name == owner_name {
                (second, first)
            } else {
                return None;
            }
        };
        let ReferenceTarget::Note(owner_table) = owner.target else {
            return None;
        };
        Some(Self {
            name,
            owner_table,
            property,
        })
    }

    pub(in crate::schema) fn is_owned_by(&self, note_table: &TableName) -> bool {
        self.owner_table == *note_table
    }

    pub(in crate::schema) fn to_property_schema(&self) -> PropertySchema {
        self.property.to_property_schema(Cardinality::Multiple {
            junction_table: self.name.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::classified_tables::ClassifiedTables;
    use crate::schema::raw_table::RawTables;
    use crate::schema::raw_table::test_support::{
        choice, foreign_key, junction, note, other_table, summary,
    };

    fn properties_of(note_table: &str, tables: Vec<RawTable>) -> Vec<String> {
        let note_table = TableName::new(note_table);
        let properties: Vec<PropertySchema> = ClassifiedTables::new(RawTables(tables))
            .junctions
            .iter()
            .filter(|j| j.is_owned_by(&note_table))
            .map(JunctionTable::to_property_schema)
            .collect();
        summary(&properties)
    }

    fn properties_of_task(tables: Vec<RawTable>) -> Vec<String> {
        properties_of("task", tables)
    }

    fn junction_count(tables: Vec<RawTable>) -> usize {
        ClassifiedTables::new(RawTables(tables)).junctions.len()
    }

    #[test]
    fn junction_with_choice_gives_property_to_the_owner_note() {
        let tables = vec![
            note("task", &[], Vec::new()),
            choice("tag"),
            junction("task_tag", "task", ("tag", "tag")),
        ];
        assert_eq!(
            properties_of_task(tables),
            ["tag: choice tag Multiple(task_tag)"]
        );
    }

    #[test]
    fn junction_between_two_notes_gives_property_to_the_owner_note_only() {
        let tables = || {
            vec![
                note("project", &[], Vec::new()),
                note("task", &[], Vec::new()),
                junction("task_project", "task", ("project", "project")),
            ]
        };
        assert_eq!(
            properties_of("task", tables()),
            ["project: relation project Multiple(task_project)"]
        );
        assert!(properties_of("project", tables()).is_empty());
    }

    #[test]
    fn self_link_gives_one_property() {
        let tables = vec![
            note("task", &[], Vec::new()),
            junction("task_related", "task", ("related", "task")),
        ];
        assert_eq!(
            properties_of_task(tables),
            ["related: relation task Multiple(task_related)"]
        );
    }

    #[test]
    fn owner_column_name_ignores_ascii_case_and_may_come_second() {
        let t = other_table(
            "task_tag",
            &["tag", "OWNER"],
            vec![
                foreign_key(0, "tag", "tag", None),
                foreign_key(1, "OWNER", "task", None),
            ],
        );
        let tables = vec![note("task", &[], Vec::new()), choice("tag"), t];
        assert_eq!(
            properties_of_task(tables),
            ["tag: choice tag Multiple(task_tag)"]
        );
    }

    #[test]
    fn junction_without_owner_column_is_not_a_junction() {
        let t = other_table(
            "task_tag",
            &["task", "tag"],
            vec![
                foreign_key(0, "task", "task", None),
                foreign_key(1, "tag", "tag", None),
            ],
        );
        let tables = vec![note("task", &[], Vec::new()), choice("tag"), t];
        assert_eq!(junction_count(tables), 0);
    }

    #[test]
    fn owner_referencing_a_choice_is_not_a_junction() {
        let t = other_table(
            "tag_task",
            &["owner", "task"],
            vec![
                foreign_key(0, "owner", "tag", None),
                foreign_key(1, "task", "task", None),
            ],
        );
        let tables = vec![note("task", &[], Vec::new()), choice("tag"), t];
        assert_eq!(junction_count(tables), 0);
    }

    #[test]
    fn three_references_is_not_a_junction() {
        let t = other_table(
            "t",
            &["owner", "b", "c"],
            vec![
                foreign_key(0, "owner", "task", None),
                foreign_key(1, "b", "task", None),
                foreign_key(2, "c", "tag", None),
            ],
        );
        let tables = vec![note("task", &[], Vec::new()), choice("tag"), t];
        assert_eq!(junction_count(tables), 0);
    }

    #[test]
    fn two_references_on_one_column_is_not_a_junction() {
        let t = other_table(
            "t",
            &["owner", "b"],
            vec![
                foreign_key(0, "owner", "task", None),
                foreign_key(1, "owner", "tag", None),
            ],
        );
        let tables = vec![note("task", &[], Vec::new()), choice("tag"), t];
        assert_eq!(junction_count(tables), 0);
    }

    #[test]
    fn composite_key_and_other_target_column_do_not_count_in_junction() {
        let composite = other_table(
            "c",
            &["owner", "b"],
            vec![
                foreign_key(0, "owner", "task", Some("id")),
                foreign_key(0, "b", "task", Some("id")),
            ],
        );
        let other_column = other_table(
            "o",
            &["owner", "b"],
            vec![
                foreign_key(0, "owner", "task", None),
                foreign_key(1, "b", "task", Some("title")),
            ],
        );
        let tables = vec![note("task", &[], Vec::new()), composite, other_column];
        assert_eq!(junction_count(tables), 0);
    }

    #[test]
    fn junction_may_have_extra_columns_and_personal_foreign_keys() {
        let t = other_table(
            "task_tag",
            &["owner", "tag", "memo_ref", "added"],
            vec![
                foreign_key(0, "owner", "task", None),
                foreign_key(1, "tag", "tag", None),
                foreign_key(2, "memo_ref", "memo", None),
            ],
        );
        let tables = vec![note("task", &[], Vec::new()), choice("tag"), t];
        assert_eq!(
            properties_of_task(tables),
            ["tag: choice tag Multiple(task_tag)"]
        );
    }

    #[test]
    fn one_reference_and_one_personal_foreign_key_is_not_a_junction() {
        let t = other_table(
            "t",
            &["owner", "memo_ref"],
            vec![
                foreign_key(0, "owner", "task", None),
                foreign_key(1, "memo_ref", "memo", None),
            ],
        );
        let tables = vec![note("task", &[], Vec::new()), t];
        assert_eq!(junction_count(tables), 0);
    }
}
