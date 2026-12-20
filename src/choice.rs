mod choice_id;
mod label;

pub use choice_id::ChoiceId;
pub use label::Label;

use rusqlite::{Connection, Row};

use crate::catalog::TableName;
use crate::error::InternalSqliteError;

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
}

pub(crate) fn select_all(
    conn: &Connection,
    table: &TableName,
) -> Result<Vec<Choice>, InternalSqliteError> {
    let sql = format!(
        "SELECT id, label FROM {} ORDER BY label, id",
        table.quoted()
    );
    let mut stmt = conn.prepare(&sql)?;
    let choices = stmt.query_map([], to_choice)?.collect::<Result<_, _>>()?;
    Ok(choices)
}

pub(crate) fn insert(
    conn: &Connection,
    table: &TableName,
    id: &str,
    label: &str,
) -> Result<(), InternalSqliteError> {
    let sql = format!("INSERT INTO {} (id, label) VALUES (?1, ?2)", table.quoted());
    conn.execute(&sql, [id, label])?;
    Ok(())
}

pub(crate) fn update_label(
    conn: &Connection,
    table: &TableName,
    id: &ChoiceId,
    label: &str,
) -> Result<usize, InternalSqliteError> {
    let sql = format!("UPDATE {} SET label = ?1 WHERE id = ?2", table.quoted());
    Ok(conn.execute(&sql, [label, id.as_str()])?)
}

pub(crate) fn delete(
    conn: &Connection,
    table: &TableName,
    id: &ChoiceId,
) -> Result<usize, InternalSqliteError> {
    let sql = format!("DELETE FROM {} WHERE id = ?1", table.quoted());
    Ok(conn.execute(&sql, [id.as_str()])?)
}

fn to_choice(row: &Row) -> rusqlite::Result<Choice> {
    Ok(Choice::new(
        ChoiceId::new(row.get::<_, String>(0)?),
        Label::new(row.get::<_, String>(1)?),
    ))
}
