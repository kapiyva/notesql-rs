use super::ScalarType;
use crate::catalog::{ColumnName, PropertyName, TableName};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertySchema {
    name: PropertyName,
    kind: PropertyKind,
}

impl PropertySchema {
    pub(in crate::catalog) fn new(name: PropertyName, kind: PropertyKind) -> Self {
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
    pub(crate) fn owner_column(&self) -> Option<&OwnerColumn> {
        match self {
            Self::Choice {
                cardinality: Cardinality::Multiple(owner),
                ..
            }
            | Self::Relation {
                cardinality: Cardinality::Multiple(owner),
                ..
            } => Some(owner),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Cardinality {
    Single,
    Multiple(OwnerColumn),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnerColumn {
    junction_table: TableName,
    name: ColumnName,
}

impl OwnerColumn {
    pub(crate) fn new(junction_table: TableName, name: ColumnName) -> Self {
        Self {
            junction_table,
            name,
        }
    }

    pub fn junction_table(&self) -> &TableName {
        &self.junction_table
    }

    pub fn name(&self) -> &ColumnName {
        &self.name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owner() -> OwnerColumn {
        OwnerColumn::new(TableName::new("task_tag"), ColumnName::new("task"))
    }

    #[test]
    fn multiple_choice_and_relation_have_an_owner_column() {
        let multiple = || Cardinality::Multiple(owner());
        let table = || TableName::new("tag");
        let choice = PropertyKind::Choice {
            table: table(),
            cardinality: multiple(),
        };
        let relation = PropertyKind::Relation {
            table: table(),
            cardinality: multiple(),
        };
        assert_eq!(choice.owner_column(), Some(&owner()));
        assert_eq!(relation.owner_column(), Some(&owner()));
    }

    #[test]
    fn single_choice_relation_and_value_have_no_owner_column() {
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
            assert_eq!(kind.owner_column(), None);
        }
    }
}
