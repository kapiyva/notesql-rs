use super::{Database, connection};
use crate::error::{InternalSqliteError, SqliteError};

impl Database {
    /// 渡された SQL をそのまま実行する。信用できる SQL だけを渡すこと。トランザクションでは包まないので、途中で失敗すると、そこまでの変更は残る
    pub fn execute_sql(&self, sql: &str) -> Result<(), ExecuteSqlError> {
        let executed = self
            .conn
            .execute_batch(sql)
            .map_err(InternalSqliteError::from);
        let has_unclosed_transaction = !self.conn.is_autocommit();
        let result = match (executed, has_unclosed_transaction) {
            (Ok(()), false) => Ok(()),
            (Ok(()), true) => {
                connection::rollback(&self.conn)?;
                Err(ExecuteSqlError::UnclosedTransaction)
            }
            (Err(err), false) => Err(err.into()),
            (Err(err), true) => {
                connection::rollback(&self.conn)?;
                Err(err.into())
            }
        };
        connection::enable_foreign_keys(&self.conn)?;
        result
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ExecuteSqlError {
    #[error("the SQL left a transaction open; it was rolled back")]
    UnclosedTransaction,
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for ExecuteSqlError {
    fn from(err: InternalSqliteError) -> Self {
        Self::Sqlite(err.into())
    }
}
