pub(crate) mod table;

mod catalog;
mod classified_tables;
mod name;
mod new_property;
mod note_schema;
mod raw_table;

pub use catalog::Catalog;
pub use name::{PropertyName, TableName};
pub(crate) use new_property::TargetTableError;
pub use new_property::{NewProperty, NewPropertyError};
pub use note_schema::{Cardinality, NoteSchema, PropertyKind, PropertySchema, ScalarType};
pub(crate) use raw_table::RawTables;

use self::name::ColumnName;

pub(crate) const JUNCTION_OWNER_COLUMN: &str = "owner";
