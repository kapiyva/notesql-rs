use super::reference_column::{ReferenceColumn, ReferenceTarget, find_reference_target};
use crate::catalog::raw_table::{RawColumn, RawTable};
use crate::catalog::{Cardinality, OwnerColumn, PropertySchema, TableName};

pub(in crate::catalog) struct JunctionTable {
    name: TableName,
    columns: [ReferenceColumn; 2],
}

impl JunctionTable {
    pub(super) fn from_raw(table: RawTable, targets: &[ReferenceTarget]) -> Option<Self> {
        let name = table.name;
        let columns: [ReferenceColumn; 2] = {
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
            references.try_into().ok()?
        };
        columns
            .iter()
            .any(|c| c.references_any_note())
            .then_some(Self { name, columns })
    }

    pub(in crate::catalog) fn properties_of(&self, note: &TableName) -> Vec<PropertySchema> {
        let [first, second] = &self.columns;
        let to_property_schema = |(own_side, other_side): (&ReferenceColumn, &ReferenceColumn)| {
            let owner = OwnerColumn::new(self.name.clone(), own_side.name.clone());
            other_side.to_property_schema(Cardinality::Multiple(owner))
        };
        [(first, second), (second, first)]
            .into_iter()
            .filter(|(own_side, _)| own_side.references(note))
            .map(to_property_schema)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::classified_tables::ClassifiedTables;
    use crate::catalog::raw_table::RawTables;
    use crate::catalog::raw_table::test_support::{
        choice, foreign_key, junction, note, other_table, summary,
    };

    fn properties_of_task(tables: Vec<RawTable>) -> Vec<String> {
        let task = TableName::new("task");
        let properties: Vec<PropertySchema> = ClassifiedTables::new(RawTables(tables))
            .junctions
            .iter()
            .flat_map(|j| j.properties_of(&task))
            .collect();
        summary(&properties)
    }

    fn junction_count(tables: Vec<RawTable>) -> usize {
        ClassifiedTables::new(RawTables(tables)).junctions.len()
    }

    #[test]
    fn junction_with_choice_gives_property_to_note_only() {
        let tables = vec![
            note("task", &[], Vec::new()),
            choice("tag"),
            junction("task_tag", ("task", "task"), ("tag", "tag")),
        ];
        assert_eq!(
            properties_of_task(tables),
            ["tag: choice tag Multiple(task_tag.task)"]
        );
    }

    #[test]
    fn junction_between_two_notes_gives_property_on_each_side() {
        let tables = ClassifiedTables::new(RawTables(vec![
            note("project", &[], Vec::new()),
            note("task", &[], Vec::new()),
            junction("task_project", ("task", "task"), ("project", "project")),
        ]));
        let junctions = tables.junctions;
        let on = |name: &str| -> Vec<PropertySchema> {
            junctions[0].properties_of(&TableName::new(name))
        };
        assert_eq!(
            summary(&on("task")),
            ["project: relation project Multiple(task_project.task)"]
        );
        assert_eq!(
            summary(&on("project")),
            ["task: relation task Multiple(task_project.project)"]
        );
    }

    #[test]
    fn self_link_gives_a_property_for_each_column() {
        let tables = vec![
            note("task", &[], Vec::new()),
            junction("task_link", ("task", "task"), ("related", "task")),
        ];
        assert_eq!(
            properties_of_task(tables),
            [
                "related: relation task Multiple(task_link.task)",
                "task: relation task Multiple(task_link.related)"
            ]
        );
    }

    #[test]
    fn two_choice_references_is_not_a_junction() {
        let tables = vec![
            note("task", &[], Vec::new()),
            choice("a"),
            choice("b"),
            junction("a_b", ("a", "a"), ("b", "b")),
        ];
        assert_eq!(junction_count(tables), 0);
    }

    #[test]
    fn three_references_is_not_a_junction() {
        let t = other_table(
            "t",
            &["a", "b", "c"],
            vec![
                foreign_key(0, "a", "task", None),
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
            &["a", "b"],
            vec![
                foreign_key(0, "a", "task", None),
                foreign_key(1, "a", "tag", None),
            ],
        );
        let tables = vec![note("task", &[], Vec::new()), choice("tag"), t];
        assert_eq!(junction_count(tables), 0);
    }

    #[test]
    fn composite_key_and_other_target_column_do_not_count_in_junction() {
        let composite = other_table(
            "c",
            &["a", "b"],
            vec![
                foreign_key(0, "a", "task", Some("id")),
                foreign_key(0, "b", "task", Some("id")),
            ],
        );
        let other_column = other_table(
            "o",
            &["a", "b"],
            vec![
                foreign_key(0, "a", "task", None),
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
            &["task", "tag", "memo_ref", "added"],
            vec![
                foreign_key(0, "task", "task", None),
                foreign_key(1, "tag", "tag", None),
                foreign_key(2, "memo_ref", "memo", None),
            ],
        );
        let tables = vec![note("task", &[], Vec::new()), choice("tag"), t];
        assert_eq!(
            properties_of_task(tables),
            ["tag: choice tag Multiple(task_tag.task)"]
        );
    }

    #[test]
    fn one_reference_and_one_personal_foreign_key_is_not_a_junction() {
        let t = other_table(
            "t",
            &["task", "memo_ref"],
            vec![
                foreign_key(0, "task", "task", None),
                foreign_key(1, "memo_ref", "memo", None),
            ],
        );
        let tables = vec![note("task", &[], Vec::new()), t];
        assert_eq!(junction_count(tables), 0);
    }
}
