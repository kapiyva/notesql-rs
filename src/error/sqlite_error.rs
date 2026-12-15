#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub struct SqliteError {
    code: Option<i32>,
    message: String,
}

impl SqliteError {
    pub(crate) fn new(code: Option<i32>, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// SQLite の拡張結果コード(UNIQUE 制約違反なら 19 ではなく 2067)
    pub fn code(&self) -> Option<i32> {
        self.code
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl std::fmt::Display for SqliteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.code {
            Some(code) => write!(f, "{} (code {code})", self.message),
            None => self.message.fmt(f),
        }
    }
}

impl From<InternalSqliteError> for SqliteError {
    fn from(InternalSqliteError(err): InternalSqliteError) -> Self {
        match &err {
            rusqlite::Error::SqliteFailure(failure, message) => Self::new(
                Some(failure.extended_code),
                message.clone().unwrap_or_else(|| err.to_string()),
            ),
            rusqlite::Error::SqlInputError { error, msg, .. } => {
                Self::new(Some(error.extended_code), msg.clone())
            }
            _ => Self::new(None, err.to_string()),
        }
    }
}

#[derive(Debug)]
pub(crate) struct InternalSqliteError(rusqlite::Error);

impl From<rusqlite::Error> for InternalSqliteError {
    fn from(err: rusqlite::Error) -> Self {
        Self(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_includes_code_when_present() {
        assert_eq!(
            SqliteError::new(Some(19), "boom").to_string(),
            "boom (code 19)"
        );
        assert_eq!(SqliteError::new(None, "boom").to_string(), "boom");
    }

    #[test]
    fn constraint_violation_keeps_extended_code_and_message() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let err = conn
            .execute_batch("CREATE TABLE t(x UNIQUE); INSERT INTO t VALUES (1), (1);")
            .unwrap_err();
        let sqlite = SqliteError::from(InternalSqliteError::from(err));
        assert_eq!(sqlite.code(), Some(2067));
        assert_eq!(sqlite.message(), "UNIQUE constraint failed: t.x");
    }

    #[test]
    fn syntax_error_keeps_code() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let err = conn.execute_batch("SELEC 1").unwrap_err();
        let sqlite = SqliteError::from(InternalSqliteError::from(err));
        assert_eq!(sqlite.code(), Some(1));
        assert!(!sqlite.message().is_empty());
    }

    #[test]
    fn without_failure_has_no_code() {
        let err = rusqlite::Error::QueryReturnedNoRows;
        let sqlite = SqliteError::from(InternalSqliteError::from(err));
        assert_eq!(sqlite.code(), None);
        assert!(!sqlite.message().is_empty());
    }
}
