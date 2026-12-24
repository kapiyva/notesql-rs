use super::{Database, connection};
use crate::catalog::table;
use crate::catalog::{NoteSchema, TableName};
use crate::error::{InternalSqliteError, SqliteError};

impl Database {
    pub fn create_choice_table(&self, name: &str) -> Result<TableName, CreateChoiceTableError> {
        if name.is_empty() {
            return Err(CreateChoiceTableError::EmptyName);
        }
        let name = TableName::new(name);
        if table::name_exists(&self.conn, &name)? {
            return Err(CreateChoiceTableError::NameExists(name));
        }
        connection::with_savepoint(&self.conn, || {
            table::create_choice_table(&self.conn, &name)?;
            let catalog = self.current_catalog()?;
            let stored = catalog.find_choice_table(name.as_str());
            stored.cloned().ok_or(CreateChoiceTableError::NotStored)
        })
    }

    pub fn create_note_table(&self, name: &str) -> Result<NoteSchema, CreateNoteTableError> {
        if name.is_empty() {
            return Err(CreateNoteTableError::EmptyName);
        }
        let name = TableName::new(name);
        if table::name_exists(&self.conn, &name)? {
            return Err(CreateNoteTableError::NameExists(name));
        }
        connection::with_savepoint(&self.conn, || {
            table::create_note_table(&self.conn, &name)?;
            let catalog = self.current_catalog()?;
            let stored = catalog.find_note_schema(name.as_str());
            stored.cloned().ok_or(CreateNoteTableError::NotStored)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CreateChoiceTableError {
    #[error("the table name must not be empty")]
    EmptyName,
    #[error("the name {0} is already used by a table, view or index")]
    NameExists(TableName),
    #[error("the created table could not be read back")]
    NotStored,
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for CreateChoiceTableError {
    fn from(err: InternalSqliteError) -> Self {
        Self::Sqlite(err.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CreateNoteTableError {
    #[error("the table name must not be empty")]
    EmptyName,
    #[error("the name {0} is already used by a table, view or index")]
    NameExists(TableName),
    #[error("the created table could not be read back")]
    NotStored,
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for CreateNoteTableError {
    fn from(err: InternalSqliteError) -> Self {
        Self::Sqlite(err.into())
    }
}
