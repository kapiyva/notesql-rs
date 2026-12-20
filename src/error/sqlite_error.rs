#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub struct SqliteError {
    kind: SqliteErrorKind,
    code: Option<i32>,
    message: String,
}

impl SqliteError {
    pub(crate) fn new(code: Option<i32>, message: impl Into<String>) -> Self {
        Self {
            kind: SqliteErrorKind::classify(code),
            code,
            message: message.into(),
        }
    }

    pub fn kind(&self) -> &SqliteErrorKind {
        &self.kind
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

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SqliteErrorKind {
    UniqueViolation,
    ForeignKeyViolation,
    Other,
}

impl SqliteErrorKind {
    // メッセージの文面は SQLite の版によって変わるので、拡張結果コードだけで分ける
    fn classify(code: Option<i32>) -> Self {
        match code {
            Some(CONSTRAINT_UNIQUE) => Self::UniqueViolation,
            Some(CONSTRAINT_FOREIGN_KEY) => Self::ForeignKeyViolation,
            _ => Self::Other,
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

const CONSTRAINT_UNIQUE: i32 = 2067;
const CONSTRAINT_FOREIGN_KEY: i32 = 787;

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
        assert_eq!(sqlite.kind(), &SqliteErrorKind::UniqueViolation);
    }

    #[test]
    fn foreign_key_violation_is_classified_by_code() {
        let err = SqliteError::new(Some(787), "FOREIGN KEY constraint failed");
        assert_eq!(err.kind(), &SqliteErrorKind::ForeignKeyViolation);
    }

    #[test]
    fn kind_ignores_the_message() {
        let err = SqliteError::new(Some(2067), "column label is not unique");
        assert_eq!(err.kind(), &SqliteErrorKind::UniqueViolation);
    }

    #[test]
    fn other_codes_are_other() {
        for (code, message) in [
            (Some(1555), "UNIQUE constraint failed: c.id"),
            (Some(1811), "FOREIGN KEY constraint failed"),
            (None, "UNIQUE constraint failed: c.label"),
        ] {
            let err = SqliteError::new(code, message);
            assert_eq!(err.kind(), &SqliteErrorKind::Other, "{code:?} {message}");
        }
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
