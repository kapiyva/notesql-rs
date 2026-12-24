use rusqlite::Connection;

use super::TableName;
use crate::error::InternalSqliteError;
use crate::sql_util::quote_identifier;

pub(crate) fn name_exists(
    conn: &Connection,
    name: &TableName,
) -> Result<bool, InternalSqliteError> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master \
         WHERE name = ?1 COLLATE NOCASE AND type IN ('table', 'view', 'index'))",
        [name.as_str()],
        |row| row.get(0),
    )?)
}

pub(crate) fn create_note_table(
    conn: &Connection,
    name: &TableName,
) -> Result<(), InternalSqliteError> {
    let sql = format!(
        "CREATE TABLE {} (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL, \
         created_at TEXT NOT NULL, updated_at TEXT NOT NULL)",
        quote_identifier(name.as_str())
    );
    Ok(conn.execute_batch(&sql)?)
}

pub(crate) fn create_choice_table(
    conn: &Connection,
    name: &TableName,
) -> Result<(), InternalSqliteError> {
    let sql = format!(
        "CREATE TABLE {} (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL)",
        quote_identifier(name.as_str())
    );
    Ok(conn.execute_batch(&sql)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Catalog, RawTables};

    fn table(name: &str) -> TableName {
        TableName::new(name)
    }

    fn read(conn: &Connection) -> Catalog {
        Catalog::parse(RawTables::read(conn).unwrap())
    }

    #[test]
    fn name_exists_looks_at_tables_views_and_indexes_ignoring_ascii_case() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE \"É\" (x); CREATE TABLE T (x); CREATE VIEW V AS SELECT 1; CREATE INDEX I ON T(x);
             CREATE TRIGGER G AFTER INSERT ON T BEGIN SELECT 1; END;",
        )
        .unwrap();
        for name in ["t", "v", "i"] {
            assert!(name_exists(&conn, &table(name)).unwrap(), "{name}");
        }
        assert!(name_exists(&conn, &table("É")).unwrap());
        assert!(!name_exists(&conn, &table("é")).unwrap());
        assert!(!name_exists(&conn, &table("g")).unwrap());
    }

    #[test]
    fn created_tables_are_read_back_as_note_and_choice_tables() {
        let conn = Connection::open_in_memory().unwrap();
        create_note_table(&conn, &table("n")).unwrap();
        create_choice_table(&conn, &table("c")).unwrap();
        let catalog = read(&conn);
        assert!(catalog.find_note_schema("n").is_some());
        assert!(catalog.find_choice_table("c").is_some());
    }
}
