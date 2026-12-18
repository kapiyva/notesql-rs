mod connection;

use rusqlite::Connection;
use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;

use self::connection::OpenMode;
use crate::catalog::Catalog;
use crate::error::{InternalSqliteError, SqliteError};

pub struct Database {
    conn: Connection,
    cached: RefCell<CachedCatalog>,
}

impl Database {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, OpenError> {
        Self::connect(path.as_ref(), OpenMode::Existing)
    }

    /// ファイルが既にあれば、それをそのまま開く
    pub fn create(path: impl AsRef<Path>) -> Result<Self, OpenError> {
        Self::connect(path.as_ref(), OpenMode::CreateIfMissing)
    }

    fn connect(path: &Path, mode: OpenMode) -> Result<Self, OpenError> {
        // SQLite は空のパスを、閉じると消える一時データベースとして開く
        if path.as_os_str().is_empty() {
            return Err(OpenError::EmptyPath);
        }
        let conn = connection::open(path, mode)?;
        let cached = CachedCatalog::read(&conn)?;
        Ok(Self {
            conn,
            cached: RefCell::new(cached),
        })
    }

    pub fn catalog(&self) -> Result<Arc<Catalog>, GetCatalogError> {
        let stale = self.cached.borrow().is_stale(&self.conn)?;
        if stale {
            let fresh = CachedCatalog::read(&self.conn)?;
            // ロールバックで schema_version も戻り、別の変更で同じ番号が再び使われるため保存しない
            if !self.conn.is_autocommit() {
                return Ok(fresh.catalog);
            }
            *self.cached.borrow_mut() = fresh;
        }
        Ok(Arc::clone(&self.cached.borrow().catalog))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum OpenError {
    #[error("database path must not be empty")]
    EmptyPath,
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for OpenError {
    fn from(err: InternalSqliteError) -> Self {
        Self::Sqlite(err.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum GetCatalogError {
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for GetCatalogError {
    fn from(err: InternalSqliteError) -> Self {
        Self::Sqlite(err.into())
    }
}

struct CachedCatalog {
    catalog: Arc<Catalog>,
    schema_version: i64,
}

impl CachedCatalog {
    fn read(conn: &Connection) -> Result<Self, InternalSqliteError> {
        connection::with_savepoint(conn, || {
            let schema_version = connection::schema_version(conn)?;
            let catalog = Arc::new(Catalog::read(conn)?);
            Ok(Self {
                catalog,
                schema_version,
            })
        })
    }

    fn is_stale(&self, conn: &Connection) -> Result<bool, InternalSqliteError> {
        Ok(connection::schema_version(conn)? != self.schema_version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_loads_inside_open_transaction() {
        let db = Database::create(":memory:").unwrap();
        db.conn
            .execute_batch(
                "BEGIN; CREATE TABLE n(id TEXT PRIMARY KEY, title TEXT, body TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);",
            )
            .unwrap();
        let catalog = db.catalog().unwrap();
        let names: Vec<String> = catalog
            .note_schemas()
            .iter()
            .map(|s| s.table().to_string())
            .collect();
        assert_eq!(names, vec!["n".to_string()]);
        db.conn.execute_batch("COMMIT").unwrap();
    }

    #[test]
    fn catalog_read_in_rolled_back_transaction_is_not_kept() {
        let db = Database::create(":memory:").unwrap();
        let create =
            |name: &str| format!("CREATE TABLE {name}(id TEXT PRIMARY KEY, label TEXT NOT NULL)");
        db.conn.execute_batch("BEGIN").unwrap();
        db.conn.execute_batch(&create("rolled_back")).unwrap();
        assert_eq!(
            db.catalog().unwrap().choice_tables()[0].as_str(),
            "rolled_back"
        );
        db.conn.execute_batch("ROLLBACK").unwrap();

        db.conn.execute_batch(&create("committed")).unwrap();
        let catalog = db.catalog().unwrap();
        let names: Vec<&str> = catalog.choice_tables().iter().map(|t| t.as_str()).collect();
        assert_eq!(names, ["committed"]);
    }

    #[test]
    fn database_is_send() {
        fn assert_send<T: Send>() {}
        assert_send::<Database>();
    }
}
