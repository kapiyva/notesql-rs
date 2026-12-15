mod choice_table_name;
mod classify;
mod column_shape;
mod note_table_name;
mod property_name;
mod raw_table;

pub use choice_table_name::ChoiceTableName;
pub use note_table_name::NoteTableName;
pub use property_name::PropertyName;

use rusqlite::Connection;

use self::classify::classify;
use self::raw_table::RawTable;
use crate::error::InternalSqliteError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    note_tables: Vec<NoteTableName>,
    choice_tables: Vec<ChoiceTableName>,
}

impl Catalog {
    pub(crate) fn read(conn: &Connection) -> Result<Self, InternalSqliteError> {
        Ok(classify(RawTable::read_all(conn)?))
    }

    pub fn note_tables(&self) -> &[NoteTableName] {
        &self.note_tables
    }

    pub fn choice_tables(&self) -> &[ChoiceTableName] {
        &self.choice_tables
    }
}
