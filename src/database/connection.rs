use rusqlite::{Connection, OpenFlags};
use std::borrow::Cow;
use std::path::Path;

use crate::error::InternalSqliteError;

#[derive(Debug, Clone, Copy)]
pub(super) enum OpenMode {
    Existing,
    CreateIfMissing,
}

pub(super) fn open(path: &Path, mode: OpenMode) -> Result<Connection, InternalSqliteError> {
    let create = match mode {
        OpenMode::Existing => OpenFlags::empty(),
        OpenMode::CreateIfMissing => OpenFlags::SQLITE_OPEN_CREATE,
    };
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX | create;
    let conn = Connection::open_with_flags(never_as_uri(path), flags)?;
    enable_foreign_keys(&conn)?;
    Ok(conn)
}

// SQLITE_OPEN_URI を外しても、SQLITE_USE_URI 付きでビルドされた SQLite は file: で始まる名前を URI と解釈する
fn never_as_uri(path: &Path) -> Cow<'_, Path> {
    if path.as_os_str().as_encoded_bytes().starts_with(b"file:") {
        Cow::Owned(Path::new(".").join(path))
    } else {
        Cow::Borrowed(path)
    }
}

pub(super) fn enable_foreign_keys(conn: &Connection) -> Result<(), InternalSqliteError> {
    exec(conn, "PRAGMA foreign_keys = ON")
}

pub(super) fn rollback(conn: &Connection) -> Result<(), InternalSqliteError> {
    exec(conn, "ROLLBACK")
}

pub(super) fn schema_version(conn: &Connection) -> Result<i64, InternalSqliteError> {
    Ok(conn.query_row("PRAGMA schema_version", [], |row| row.get(0))?)
}

// BEGIN は入れ子にできず、トランザクションの中から呼ばれると失敗するため SAVEPOINT にする
pub(super) fn with_savepoint<T, E: From<InternalSqliteError>>(
    conn: &Connection,
    f: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    // 最も外側の RELEASE はコミットなので失敗しうる。ROLLBACK でないとトランザクションが開いたまま残る
    let undo = if conn.is_autocommit() {
        "ROLLBACK"
    } else {
        "ROLLBACK TO notesql; RELEASE notesql"
    };
    exec(conn, "SAVEPOINT notesql")?;
    let result = f().and_then(|value| {
        exec(conn, "RELEASE notesql")?;
        Ok(value)
    });
    if result.is_err() {
        let _ = conn.execute_batch(undo);
    }
    result
}

fn exec(conn: &Connection, sql: &str) -> Result<(), InternalSqliteError> {
    Ok(conn.execute_batch(sql)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_enables_foreign_keys() {
        let enforced = |conn: &Connection| -> bool {
            conn.query_row("PRAGMA foreign_keys", [], |row| row.get(0))
                .unwrap()
        };
        let default = Connection::open_in_memory().unwrap();
        assert!(!enforced(&default), ".cargo/config.toml is not applied");

        let conn = open(Path::new(":memory:"), OpenMode::Existing).unwrap();
        assert!(enforced(&conn));
    }

    fn table_exists(conn: &Connection, name: &str) -> bool {
        conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = ?1",
            [name],
            |row| row.get::<_, i64>(0),
        )
        .unwrap()
            == 1
    }

    #[test]
    fn savepoint_keeps_changes_on_ok() {
        let conn = open(Path::new(":memory:"), OpenMode::Existing).unwrap();
        with_savepoint(&conn, || -> Result<(), InternalSqliteError> {
            conn.execute_batch("CREATE TABLE t(x)")?;
            Ok(())
        })
        .unwrap();
        assert!(table_exists(&conn, "t"));
    }

    #[derive(Debug)]
    enum TestError {
        Sqlite,
        Boom,
    }

    impl From<InternalSqliteError> for TestError {
        fn from(_: InternalSqliteError) -> Self {
            Self::Sqlite
        }
    }

    #[test]
    fn savepoint_rolls_back_on_err_and_returns_original_error() {
        let conn = open(Path::new(":memory:"), OpenMode::Existing).unwrap();
        let err = with_savepoint(&conn, || -> Result<(), TestError> {
            exec(&conn, "CREATE TABLE t(x)")?;
            Err(TestError::Boom)
        })
        .unwrap_err();
        assert!(matches!(err, TestError::Boom));
        assert!(!table_exists(&conn, "t"));
        assert!(conn.is_autocommit());
    }

    #[test]
    fn savepoint_rolls_back_inner_changes_only_inside_transaction() {
        let conn = open(Path::new(":memory:"), OpenMode::Existing).unwrap();
        conn.execute_batch("BEGIN; CREATE TABLE outer_t(x)")
            .unwrap();
        with_savepoint(&conn, || -> Result<(), TestError> {
            exec(&conn, "CREATE TABLE inner_t(x)")?;
            Err(TestError::Boom)
        })
        .unwrap_err();
        assert!(!conn.is_autocommit());
        conn.execute_batch("COMMIT").unwrap();
        assert!(table_exists(&conn, "outer_t"));
        assert!(!table_exists(&conn, "inner_t"));
    }

    #[test]
    fn savepoint_closes_transaction_when_release_fails() {
        let path = std::env::temp_dir().join(format!("notesql_release_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let conn = open(&path, OpenMode::CreateIfMissing).unwrap();
        conn.execute_batch("CREATE TABLE t(x)").unwrap();
        conn.busy_timeout(std::time::Duration::ZERO).unwrap();
        let reader = open(&path, OpenMode::Existing).unwrap();
        reader
            .execute_batch("BEGIN; SELECT count(*) FROM t")
            .unwrap();

        let result = with_savepoint(&conn, || exec(&conn, "INSERT INTO t VALUES (1)"));
        assert!(result.is_err());
        assert!(conn.is_autocommit());

        reader.execute_batch("COMMIT").unwrap();
        with_savepoint(&conn, || exec(&conn, "INSERT INTO t VALUES (2)")).unwrap();
        let rows: Vec<i64> = reader
            .prepare("SELECT x FROM t")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(rows, [2]);
        drop((conn, reader));
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn savepoint_works_inside_transaction() {
        let conn = open(Path::new(":memory:"), OpenMode::Existing).unwrap();
        conn.execute_batch("BEGIN").unwrap();
        with_savepoint(&conn, || -> Result<(), InternalSqliteError> {
            Ok(conn.execute_batch("CREATE TABLE t(x)")?)
        })
        .unwrap();
        assert!(table_exists(&conn, "t"));
        conn.execute_batch("COMMIT").unwrap();
        assert!(table_exists(&conn, "t"));
    }
}
