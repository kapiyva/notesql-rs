use super::{Database, connection};
use crate::choice::{self, Choice, ChoiceId, ReadChoiceError};
use crate::error::{InternalSqliteError, SqliteError, SqliteErrorKind};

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
        let id = ChoiceId::new(self.new_uuid()?);
        connection::with_savepoint(&self.conn, || {
            choice::insert(&self.conn, table, id.as_str(), label)?;
            choice::select_one(&self.conn, table, &id)?.ok_or(CreateChoiceError::NotStored)
        })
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
        connection::with_savepoint(&self.conn, || {
            let updated = choice::update_label(&self.conn, table, id, label)?;
            if updated == 0 {
                return Err(RenameChoiceError::ChoiceNotFound(id.clone()));
            }
            choice::select_one(&self.conn, table, id)?.ok_or(RenameChoiceError::NotStored)
        })
    }

    /// 参照は宣言された ON DELETE に従い、制約に違反すると何も消えない。ON DELETE RESTRICT の参照が残っているときは Sqlite になる
    pub fn delete_choice(&self, table: &str, id: &ChoiceId) -> Result<(), DeleteChoiceError> {
        let catalog = self.current_catalog()?;
        let table = catalog
            .find_choice_table(table)
            .ok_or_else(|| DeleteChoiceError::NotChoiceTable(table.to_owned()))?;
        let to_delete_error = |err: InternalSqliteError| {
            let err = SqliteError::from(err);
            match err.kind() {
                SqliteErrorKind::ForeignKeyViolation => DeleteChoiceError::StillReferenced,
                _ => DeleteChoiceError::Sqlite(err),
            }
        };
        connection::with_savepoint(&self.conn, || {
            let deleted = choice::delete(&self.conn, table, id).map_err(to_delete_error)?;
            match deleted {
                0 => Err(DeleteChoiceError::ChoiceNotFound(id.clone())),
                _ => Ok(()),
            }
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum GetChoicesError {
    #[error("{0:?} is not a choice table")]
    NotChoiceTable(String),
    #[error("a choice row has a non-text id or label: {0:?}")]
    InvalidRow(Option<ChoiceId>),
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<ReadChoiceError> for GetChoicesError {
    fn from(err: ReadChoiceError) -> Self {
        match err {
            ReadChoiceError::Sqlite(err) => Self::Sqlite(err.into()),
            ReadChoiceError::InvalidRow(id) => Self::InvalidRow(id),
        }
    }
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
    #[error("the written choice could not be read back")]
    NotStored,
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<ReadChoiceError> for CreateChoiceError {
    fn from(err: ReadChoiceError) -> Self {
        match err {
            ReadChoiceError::Sqlite(err) => Self::Sqlite(err.into()),
            ReadChoiceError::InvalidRow(_) => Self::NotStored,
        }
    }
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
    #[error("the written choice could not be read back")]
    NotStored,
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<ReadChoiceError> for RenameChoiceError {
    fn from(err: ReadChoiceError) -> Self {
        match err {
            ReadChoiceError::Sqlite(err) => Self::Sqlite(err.into()),
            ReadChoiceError::InvalidRow(_) => Self::NotStored,
        }
    }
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
    #[error("the choice is still referenced")]
    StillReferenced,
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for DeleteChoiceError {
    fn from(err: InternalSqliteError) -> Self {
        Self::Sqlite(err.into())
    }
}
