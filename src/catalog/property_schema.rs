use super::{PropertyName, TableName, ValueType};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertySchema {
    name: PropertyName,
    kind: PropertyKind,
}

impl PropertySchema {
    pub(super) fn new(name: PropertyName, kind: PropertyKind) -> Self {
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
pub enum PropertyKind {
    Value(ValueType),
    Choice {
        table: TableName,
        cardinality: Cardinality,
    },
    Relation {
        table: TableName,
        cardinality: Cardinality,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cardinality {
    Single,
    Multiple,
}
