use super::ScalarType;
use crate::schema::{PropertyName, TableName};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertySchema {
    name: PropertyName,
    kind: PropertyKind,
}

impl PropertySchema {
    pub(in crate::schema) fn new(name: PropertyName, kind: PropertyKind) -> Self {
        Self { name, kind }
    }

    pub fn name(&self) -> &PropertyName {
        &self.name
    }

    pub fn kind(&self) -> &PropertyKind {
        &self.kind
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PropertyKind {
    Scalar(ScalarType),
    Choice {
        table: TableName,
        cardinality: Cardinality,
    },
    Relation {
        table: TableName,
        cardinality: Cardinality,
    },
}

impl PropertyKind {
    pub(crate) fn is_multiple(&self) -> bool {
        matches!(
            self,
            Self::Choice {
                cardinality: Cardinality::Multiple { .. },
                ..
            } | Self::Relation {
                cardinality: Cardinality::Multiple { .. },
                ..
            }
        )
    }

    pub(crate) fn junction_table(&self) -> Option<&TableName> {
        match self {
            Self::Choice {
                cardinality: Cardinality::Multiple { junction_table },
                ..
            }
            | Self::Relation {
                cardinality: Cardinality::Multiple { junction_table },
                ..
            } => Some(junction_table),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Cardinality {
    Single,
    Multiple { junction_table: TableName },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn junction_table() -> TableName {
        TableName::new("task_tag")
    }

    #[test]
    fn multiple_choice_and_relation_are_multiple_and_have_a_junction_table() {
        let multiple = || Cardinality::Multiple {
            junction_table: junction_table(),
        };
        let table = || TableName::new("tag");
        let choice = PropertyKind::Choice {
            table: table(),
            cardinality: multiple(),
        };
        let relation = PropertyKind::Relation {
            table: table(),
            cardinality: multiple(),
        };
        assert!(choice.is_multiple());
        assert!(relation.is_multiple());
        assert_eq!(choice.junction_table(), Some(&junction_table()));
        assert_eq!(relation.junction_table(), Some(&junction_table()));
    }

    #[test]
    fn single_choice_relation_and_value_are_not_multiple_and_have_no_junction_table() {
        let table = || TableName::new("tag");
        let single = [
            PropertyKind::Choice {
                table: table(),
                cardinality: Cardinality::Single,
            },
            PropertyKind::Relation {
                table: table(),
                cardinality: Cardinality::Single,
            },
            PropertyKind::Scalar(ScalarType::Text),
        ];
        for kind in single {
            assert!(!kind.is_multiple());
            assert_eq!(kind.junction_table(), None);
        }
    }
}
