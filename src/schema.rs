pub(crate) mod table;

mod catalog;
mod classified_tables;
mod name;
mod new_property;
mod note_schema;
mod raw_table;

pub use catalog::Catalog;
pub use name::{ColumnName, PropertyName, TableName};
pub use new_property::{NewProperty, NewPropertyError, NewRelations};
pub use note_schema::{
    Cardinality, NoteSchema, OwnerColumn, PropertyKind, PropertySchema, ScalarType,
};
pub(crate) use raw_table::RawTables;
