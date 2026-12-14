use rusqlite::Connection;

use crate::error::InternalSqliteError;

#[derive(Debug)]
pub(super) struct RawTable {
    pub(super) name: String,
    pub(super) columns: Vec<RawColumn>,
}

impl RawTable {
    pub(super) fn read_all(conn: &Connection) -> Result<Vec<Self>, InternalSqliteError> {
        table_names(conn)?
            .into_iter()
            .map(|name| {
                let columns = columns(conn, &name)?;
                Ok(Self { name, columns })
            })
            .collect()
    }
}

#[derive(Debug)]
pub(super) struct RawColumn {
    pub(super) name: String,
    pub(super) declared_type: String,
    pub(super) not_null: bool,
    pub(super) pk_position: i64,
}

fn table_names(conn: &Connection) -> Result<Vec<String>, InternalSqliteError> {
    // 読み込まれていないモジュールの仮想テーブルは pragma_table_info がエラーになり、カタログ全体を読めなくする
    let mut stmt = conn.prepare(
        "SELECT name FROM sqlite_master \
             WHERE type = 'table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' \
             AND sql NOT LIKE 'CREATE VIRTUAL TABLE%'",
    )?;
    let names = stmt
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(names)
}

fn columns(conn: &Connection, table: &str) -> Result<Vec<RawColumn>, InternalSqliteError> {
    let mut stmt = conn.prepare("SELECT name, type, \"notnull\", pk FROM pragma_table_info(?1)")?;
    let columns = stmt
        .query_map([table], |row| {
            Ok(RawColumn {
                name: row.get(0)?,
                declared_type: row.get(1)?,
                not_null: row.get(2)?,
                pk_position: row.get(3)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(columns)
}
