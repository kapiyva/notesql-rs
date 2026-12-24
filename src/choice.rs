mod choice_id;
mod label;

pub use choice_id::ChoiceId;
pub use label::Label;

use rusqlite::{Connection, OptionalExtension, Row};

use crate::catalog::TableName;
use crate::error::InternalSqliteError;
use crate::sql_util::{self, ColumnValues, quote_identifier};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    id: ChoiceId,
    label: Label,
}

impl Choice {
    pub(crate) fn new(id: ChoiceId, label: Label) -> Self {
        Self { id, label }
    }

    pub fn id(&self) -> &ChoiceId {
        &self.id
    }

    pub fn label(&self) -> &Label {
        &self.label
    }

    pub(crate) fn with_label(self, label: Label) -> Self {
        Self { label, ..self }
    }
}

const SELECTED_COLUMNS: &str = "CASE WHEN typeof(id) = 'text' THEN id END, \
     CASE WHEN typeof(label) = 'text' THEN label END";

pub(crate) fn select_all(
    conn: &Connection,
    table: &TableName,
) -> Result<Vec<Choice>, ReadChoiceError> {
    let sql = format!(
        "SELECT {SELECTED_COLUMNS} FROM {} ORDER BY label, id",
        quote_identifier(table.as_str())
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows: Vec<ParsedRow> = stmt.query_map([], parse_row)?.collect::<Result<_, _>>()?;
    rows.into_iter()
        .collect::<Result<_, _>>()
        .map_err(ReadChoiceError::InvalidRow)
}

pub(crate) fn select_one(
    conn: &Connection,
    table: &TableName,
    id: &ChoiceId,
) -> Result<Option<Choice>, ReadChoiceError> {
    let sql = format!(
        "SELECT {SELECTED_COLUMNS} FROM {} WHERE id = ?1",
        quote_identifier(table.as_str())
    );
    let row = conn.query_row(&sql, [id.as_str()], parse_row).optional()?;
    row.transpose().map_err(ReadChoiceError::InvalidRow)
}

// OR ABORT にする。カラムの ON CONFLICT REPLACE で既存の行が消えるのを防ぐためで、トリガーの中の OR IGNORE もエラーになる
pub(crate) fn save(
    conn: &Connection,
    table: &TableName,
    choice: &Choice,
) -> Result<(), InternalSqliteError> {
    let sql = format!(
        "INSERT OR ABORT INTO {} (id, label) VALUES (?1, ?2) \
         ON CONFLICT (id) DO UPDATE SET label = excluded.label",
        quote_identifier(table.as_str())
    );
    conn.execute(&sql, [choice.id.as_str(), choice.label.as_str()])?;
    Ok(())
}

#[expect(dead_code)]
pub(crate) fn insert(
    conn: &Connection,
    table: &TableName,
    choice: &Choice,
) -> Result<(), InternalSqliteError> {
    let values = ColumnValues::new()
        .set("id", choice.id.as_str().to_owned())
        .set("label", choice.label.as_str().to_owned());
    sql_util::insert(conn, table.as_str(), &values)
}

#[expect(dead_code)]
pub(crate) fn update(
    conn: &Connection,
    table: &TableName,
    choice: &Choice,
) -> Result<usize, InternalSqliteError> {
    let values = ColumnValues::new().set("label", choice.label.as_str().to_owned());
    sql_util::update(conn, table.as_str(), choice.id.as_str(), &values)
}

pub(crate) fn delete(
    conn: &Connection,
    table: &TableName,
    id: &ChoiceId,
) -> Result<usize, InternalSqliteError> {
    let sql = format!(
        "DELETE FROM {} WHERE id = ?1",
        quote_identifier(table.as_str())
    );
    Ok(conn.execute(&sql, [id.as_str()])?)
}

#[derive(Debug)]
pub(crate) enum ReadChoiceError {
    Sqlite(InternalSqliteError),
    InvalidRow(Option<ChoiceId>),
}

impl From<rusqlite::Error> for ReadChoiceError {
    fn from(err: rusqlite::Error) -> Self {
        Self::Sqlite(err.into())
    }
}

type ParsedRow = Result<Choice, Option<ChoiceId>>;

fn parse_row(row: &Row) -> rusqlite::Result<ParsedRow> {
    let id: Option<String> = row.get(0)?;
    let label: Option<String> = row.get(1)?;
    Ok(match (id, label) {
        (Some(id), Some(label)) => Ok(Choice::new(ChoiceId::new(id), Label::new(label))),
        (id, _) => Err(id.map(ChoiceId::new)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_with(rows: &str) -> (Connection, TableName) {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(&format!(
            "CREATE TABLE c (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL); INSERT INTO c VALUES {rows};"
        ))
        .unwrap();
        (conn, TableName::new("c"))
    }

    #[test]
    fn text_rows_become_choices() {
        let (conn, table) = table_with("('a', 'A')");
        let choices = select_all(&conn, &table).unwrap();
        assert_eq!(choices, [Choice::new(ChoiceId::new("a"), Label::new("A"))]);
    }

    #[test]
    fn non_text_label_is_an_invalid_row_with_its_id() {
        let (conn, table) = table_with("('a', 'A'), ('b', x'00ff')");
        let Err(ReadChoiceError::InvalidRow(id)) = select_all(&conn, &table) else {
            panic!("expected an invalid row");
        };
        assert_eq!(id, Some(ChoiceId::new("b")));
    }

    #[test]
    fn non_text_id_is_an_invalid_row_without_id() {
        let (conn, table) = table_with("(x'00ff', 'A')");
        let Err(ReadChoiceError::InvalidRow(id)) = select_all(&conn, &table) else {
            panic!("expected an invalid row");
        };
        assert_eq!(id, None);
    }
}
