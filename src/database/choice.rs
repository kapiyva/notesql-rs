use super::Database;
use crate::choice::{self, Choice, ChoiceId, Label};
use crate::error::{InternalSqliteError, SqliteError};

impl Database {
    pub fn choices(&self, table: &str) -> Result<Vec<Choice>, GetChoicesError> {
        let catalog = self.current_catalog()?;
        let table = catalog
            .find_choice_table(table)
            .ok_or_else(|| GetChoicesError::NotChoiceTable(table.to_owned()))?;
        Ok(choice::select_all(&self.conn, table)?)
    }

    pub fn create_choice(&self, table: &str, label: &str) -> Result<Choice, CreateChoiceError> {
        let catalog = self.current_catalog()?;
        let table = catalog
            .find_choice_table(table)
            .ok_or_else(|| CreateChoiceError::NotChoiceTable(table.to_owned()))?;
        let id = self.new_uuid()?;
        choice::insert(&self.conn, table, &id, label)?;
        Ok(Choice::new(ChoiceId::new(id), Label::new(label)))
    }

    pub fn rename_choice(
        &self,
        table: &str,
        id: &ChoiceId,
        label: &str,
    ) -> Result<Choice, RenameChoiceError> {
        let catalog = self.current_catalog()?;
        let table = catalog
            .find_choice_table(table)
            .ok_or_else(|| RenameChoiceError::NotChoiceTable(table.to_owned()))?;
        match choice::update_label(&self.conn, table, id, label)? {
            0 => Err(RenameChoiceError::ChoiceNotFound(id.clone())),
            _ => Ok(Choice::new(id.clone(), Label::new(label))),
        }
    }

    /// 参照は、宣言された ON DELETE に従って消えるか NULL になる
    pub fn delete_choice(&self, table: &str, id: &ChoiceId) -> Result<(), DeleteChoiceError> {
        let catalog = self.current_catalog()?;
        let table = catalog
            .find_choice_table(table)
            .ok_or_else(|| DeleteChoiceError::NotChoiceTable(table.to_owned()))?;
        match choice::delete(&self.conn, table, id)? {
            0 => Err(DeleteChoiceError::ChoiceNotFound(id.clone())),
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum GetChoicesError {
    #[error("{0:?} is not a choice table")]
    NotChoiceTable(String),
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for GetChoicesError {
    fn from(err: InternalSqliteError) -> Self {
        Self::Sqlite(err.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CreateChoiceError {
    #[error("{0:?} is not a choice table")]
    NotChoiceTable(String),
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for CreateChoiceError {
    fn from(err: InternalSqliteError) -> Self {
        Self::Sqlite(err.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RenameChoiceError {
    #[error("{0:?} is not a choice table")]
    NotChoiceTable(String),
    #[error("choice {0} not found")]
    ChoiceNotFound(ChoiceId),
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for RenameChoiceError {
    fn from(err: InternalSqliteError) -> Self {
        Self::Sqlite(err.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum DeleteChoiceError {
    #[error("{0:?} is not a choice table")]
    NotChoiceTable(String),
    #[error("choice {0} not found")]
    ChoiceNotFound(ChoiceId),
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for DeleteChoiceError {
    fn from(err: InternalSqliteError) -> Self {
        Self::Sqlite(err.into())
    }
}
