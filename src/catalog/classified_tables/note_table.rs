use super::is_required_note_column;
use super::reference_column::{ReferenceTarget, find_reference_target};
use crate::catalog::raw_table::{RawColumn, RawTable};
use crate::catalog::{
    Cardinality, PropertyKind, PropertyName, PropertySchema, ScalarType, TableName,
};

pub(in crate::catalog) struct NoteTable {
    pub(in crate::catalog) name: TableName,
    pub(in crate::catalog) properties: Vec<PropertySchema>,
}

impl NoteTable {
    pub(super) fn from_raw(table: RawTable, targets: &[ReferenceTarget]) -> Self {
        let properties = {
            let to_property_schema = |column: RawColumn| {
                let kind = match find_reference_target(&column, targets) {
                    Some(target) => target.to_property_kind(Cardinality::Single),
                    None => PropertyKind::Scalar(ScalarType::infer(&column)),
                };
                PropertySchema::new(PropertyName::new(column.name.as_str()), kind)
            };
            table
                .columns
                .into_iter()
                .filter(|c| !is_required_note_column(&c.name))
                .map(to_property_schema)
                .collect()
        };
        Self {
            name: table.name,
            properties,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::raw_table::test_support::{foreign_key, note, summary};

    fn targets(notes: &[&str], choices: &[&str]) -> Vec<ReferenceTarget> {
        let notes = notes
            .iter()
            .map(|n| ReferenceTarget::Note(TableName::new(*n)));
        let choices = choices
            .iter()
            .map(|n| ReferenceTarget::Choice(TableName::new(*n)));
        notes.chain(choices).collect()
    }

    #[test]
    fn columns_except_required_ones_become_properties_in_order() {
        let targets = targets(&["n", "m"], &["s"]);
        let n = NoteTable::from_raw(
            note(
                "n",
                &["z", "due_at", "a"],
                vec![foreign_key(0, "a", "s", None)],
            ),
            &targets,
        );
        let m = NoteTable::from_raw(note("m", &[], Vec::new()), &targets);
        assert_eq!(n.name.as_str(), "n");
        assert_eq!(
            summary(&n.properties),
            ["z: Text", "due_at: Timestamp", "a: choice s Single"]
        );
        assert!(m.properties.is_empty());
    }

    #[test]
    fn foreign_key_that_is_not_a_reference_gives_a_value() {
        let n = NoteTable::from_raw(
            note(
                "n",
                &["other", "composite_a", "composite_b", "personal"],
                vec![
                    foreign_key(0, "other", "s", Some("label")),
                    foreign_key(1, "composite_a", "s", Some("id")),
                    foreign_key(1, "composite_b", "s", Some("label")),
                    foreign_key(2, "personal", "memo", None),
                ],
            ),
            &targets(&["n"], &["s"]),
        );
        assert_eq!(
            summary(&n.properties),
            [
                "other: Text",
                "composite_a: Text",
                "composite_b: Text",
                "personal: Text"
            ]
        );
    }
}
