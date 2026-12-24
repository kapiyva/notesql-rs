use super::{Database, connection};
use crate::choice::{self, Choice, ChoiceId, Label, ReadChoiceError};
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
        let new = Choice::new(ChoiceId::new(self.new_uuid()?), Label::new(label));
        connection::with_savepoint(&self.conn, || {
            choice::insert(&self.conn, table, &new)?;
            choice::select_one(&self.conn, table, new.id())?.ok_or(CreateChoiceError::NotStored)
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
        let renamed = Choice::new(id.clone(), Label::new(label));
        connection::with_savepoint(&self.conn, || {
            // 書き込みより先に読むと、ほかの接続の書き込みが終わるのを待たずに SQLITE_BUSY になる
            let updated = choice::update(&self.conn, table, &renamed)?;
            match (updated, choice::select_one(&self.conn, table, id)?) {
                (0, None) => Err(RenameChoiceError::ChoiceNotFound(id.clone())),
                (0, Some(_)) | (_, None) => Err(RenameChoiceError::NotStored),
                (_, Some(choice)) => Ok(choice),
            }
        })
    }

    /// 参照は宣言された ON DELETE に従い、制約に違反すると何も消えない。ON DELETE RESTRICT の参照が残っているときは Sqlite になる
    pub fn delete_choice(&self, table: &str, id: &ChoiceId) -> Result<(), DeleteChoiceError> {
        let catalog = self.current_catalog()?;
        let table = catalog
            .find_choice_table(table)
            .ok_or_else(|| DeleteChoiceError::NotChoiceTable(table.to_owned()))?;
        connection::with_savepoint(&self.conn, || {
            let deleted = choice::delete(&self.conn, table, id)?;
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
        let err = SqliteError::from(err);
        match err.kind() {
            SqliteErrorKind::ForeignKeyViolation => Self::StillReferenced,
            _ => Self::Sqlite(err),
        }
    }
}
