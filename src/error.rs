mod sqlite_error;

pub(crate) use sqlite_error::InternalSqliteError;
pub use sqlite_error::{SqliteError, SqliteErrorKind};
