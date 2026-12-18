mod classified_tables;
mod column_shape;
mod junction_table;
mod note_schema;
mod note_table;
mod property_name;
mod property_schema;
mod raw_table;
mod reference_column;
mod table_name;
mod value_type;

pub use note_schema::NoteSchema;
pub use property_name::PropertyName;
pub use property_schema::{Cardinality, PropertyKind, PropertySchema};
pub use table_name::TableName;
pub use value_type::ValueType;

use rusqlite::Connection;

use self::classified_tables::ClassifiedTables;
use self::raw_table::RawTable;
use crate::error::InternalSqliteError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    note_schemas: Vec<NoteSchema>,
    choice_tables: Vec<TableName>,
}

impl Catalog {
    pub(crate) fn read(conn: &Connection) -> Result<Self, InternalSqliteError> {
        let ClassifiedTables {
            notes,
            choices,
            junctions,
        } = ClassifiedTables::new(RawTable::read_all(conn)?);
        Ok(Self {
            note_schemas: notes
                .into_iter()
                .map(|note| NoteSchema::new(note, &junctions))
                .collect(),
            choice_tables: choices,
        })
    }

    pub fn note_schemas(&self) -> &[NoteSchema] {
        &self.note_schemas
    }

    pub fn choice_tables(&self) -> &[TableName] {
        &self.choice_tables
    }
}
