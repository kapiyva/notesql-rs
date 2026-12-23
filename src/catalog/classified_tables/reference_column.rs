use crate::catalog::raw_table::RawColumn;
use crate::catalog::{
    Cardinality, ColumnName, PropertyKind, PropertyName, PropertySchema, TableName,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReferenceColumn {
    pub(super) name: ColumnName,
    pub(super) target: ReferenceTarget,
}

impl ReferenceColumn {
    pub(super) fn references(&self, note: &TableName) -> bool {
        matches!(&self.target, ReferenceTarget::Note(target) if target == note)
    }

    pub(super) fn references_any_note(&self) -> bool {
        matches!(self.target, ReferenceTarget::Note(_))
    }

    pub(super) fn to_property_schema(&self, cardinality: Cardinality) -> PropertySchema {
        PropertySchema::new(
            PropertyName::new(self.name.as_str()),
            self.target.to_property_kind(cardinality),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ReferenceTarget {
    Note(TableName),
    Choice(TableName),
}

impl ReferenceTarget {
    pub(super) fn to_property_kind(&self, cardinality: Cardinality) -> PropertyKind {
        match self {
            Self::Note(table) => PropertyKind::Relation {
                table: table.clone(),
                cardinality,
            },
            Self::Choice(table) => PropertyKind::Choice {
                table: table.clone(),
                cardinality,
            },
        }
    }

    fn table(&self) -> &TableName {
        match self {
            Self::Note(table) | Self::Choice(table) => table,
        }
    }
}

pub(super) fn find_reference_target(
    column: &RawColumn,
    targets: &[ReferenceTarget],
) -> Option<ReferenceTarget> {
    let written = column
        .foreign_key_target
        .as_ref()
        .filter(|t| t.is_id_column())?;
    let is_written_table = |target: &&ReferenceTarget| target.table() == &written.table;
    targets.iter().find(is_written_table).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::OwnerColumn;
    use crate::catalog::raw_table::RawTable;
    use crate::catalog::raw_table::test_support::{choice, foreign_key, note};

    fn note_target(name: &str) -> ReferenceTarget {
        ReferenceTarget::Note(TableName::new(name))
    }

    fn choice_target(name: &str) -> ReferenceTarget {
        ReferenceTarget::Choice(TableName::new(name))
    }

    fn reference(name: &str, target: ReferenceTarget) -> ReferenceColumn {
        ReferenceColumn {
            name: ColumnName::new(name),
            target,
        }
    }

    fn references_of_first_note(first: RawTable, others: Vec<RawTable>) -> Vec<ReferenceColumn> {
        let mut targets = vec![ReferenceTarget::Note(first.name.clone())];
        targets.extend(
            others
                .iter()
                .map(|t| ReferenceTarget::Choice(t.name.clone())),
        );
        let to_reference = |column: &RawColumn| {
            let target = find_reference_target(column, &targets)?;
            Some(reference(column.name.as_str(), target))
        };
        first.columns.iter().filter_map(to_reference).collect()
    }

    #[test]
    fn target_table_ignores_ascii_case_and_keeps_catalog_spelling() {
        let found = references_of_first_note(
            note("n", &["a"], vec![foreign_key(0, "a", "TAG", None)]),
            vec![choice("Tag")],
        );
        assert_eq!(found, [reference("a", choice_target("Tag"))]);
    }

    #[test]
    fn single_reference_to_note_and_choice() {
        let found = references_of_first_note(
            note(
                "n",
                &["parent", "state"],
                vec![
                    foreign_key(0, "parent", "n", Some("id")),
                    foreign_key(1, "state", "s", None),
                ],
            ),
            vec![choice("s")],
        );
        assert_eq!(
            found,
            [
                reference("parent", note_target("n")),
                reference("state", choice_target("s"))
            ]
        );
    }

    #[test]
    fn omitted_target_column_and_case_differences_are_accepted() {
        let found = references_of_first_note(
            note(
                "n",
                &["a", "b"],
                vec![
                    foreign_key(0, "a", "S", None),
                    foreign_key(1, "b", "s", Some("ID")),
                ],
            ),
            vec![choice("s")],
        );
        assert_eq!(
            found,
            [
                reference("a", choice_target("s")),
                reference("b", choice_target("s"))
            ]
        );
    }

    #[test]
    fn foreign_key_that_is_not_a_reference_is_ignored() {
        let found = references_of_first_note(
            note(
                "n",
                &[
                    "other",
                    "composite_a",
                    "composite_b",
                    "personal",
                    "dangling",
                ],
                vec![
                    foreign_key(0, "other", "s", Some("label")),
                    foreign_key(1, "composite_a", "s", Some("id")),
                    foreign_key(1, "composite_b", "s", Some("label")),
                    foreign_key(2, "personal", "memo", None),
                    foreign_key(3, "dangling", "nope", None),
                ],
            ),
            vec![choice("s")],
        );
        assert!(found.is_empty());
    }

    #[test]
    fn to_property_schema_keeps_name_and_target_with_given_cardinality() {
        let owner_column = OwnerColumn::new(TableName::new("task_tag"), ColumnName::new("task"));
        let property = reference("tag", choice_target("tag"))
            .to_property_schema(Cardinality::Multiple(owner_column.clone()));
        assert_eq!(
            property,
            PropertySchema::new(
                PropertyName::new("tag"),
                PropertyKind::Choice {
                    table: TableName::new("tag"),
                    cardinality: Cardinality::Multiple(owner_column),
                }
            )
        );
    }
}
