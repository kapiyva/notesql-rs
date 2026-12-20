mod choice_id;
mod label;

pub use choice_id::ChoiceId;
pub use label::Label;

use rusqlite::{Connection, OptionalExtension, Row};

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

pub(crate) struct StoredChoice {
    id: Option<String>,
    label: Option<String>,
}

impl StoredChoice {
    fn from_row(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            label: row.get(1)?,
        })
    }

    pub(crate) fn into_choice(self) -> Result<Choice, Option<ChoiceId>> {
        match (self.id, self.label) {
            (Some(id), Some(label)) => Ok(Choice::new(ChoiceId::new(id), Label::new(label))),
            (id, _) => Err(id.map(ChoiceId::new)),
        }
    }
}

const STORED_COLUMNS: &str = "CASE WHEN typeof(id) = 'text' THEN id END, \
     CASE WHEN typeof(label) = 'text' THEN label END";

pub(crate) fn select_all(
    conn: &Connection,
    table: &TableName,
) -> Result<Vec<StoredChoice>, InternalSqliteError> {
    let sql = format!(
        "SELECT {STORED_COLUMNS} FROM {} ORDER BY label, id",
        table.quoted()
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([], StoredChoice::from_row)?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

pub(crate) fn select_one(
    conn: &Connection,
    table: &TableName,
    id: &ChoiceId,
) -> Result<Option<StoredChoice>, InternalSqliteError> {
    let sql = format!(
        "SELECT {STORED_COLUMNS} FROM {} WHERE id = ?1",
        table.quoted()
    );
    Ok(conn
        .query_row(&sql, [id.as_str()], StoredChoice::from_row)
        .optional()?)
}

// insert と update_label は OR ABORT にする。カラムの ON CONFLICT REPLACE で既存の行が消えるのを防ぐためで、トリガーの中の OR IGNORE もエラーになる
pub(crate) fn insert(
    conn: &Connection,
    table: &TableName,
    id: &str,
    label: &str,
) -> Result<(), InternalSqliteError> {
    let sql = format!(
        "INSERT OR ABORT INTO {} (id, label) VALUES (?1, ?2)",
        table.quoted()
    );
    conn.execute(&sql, [id, label])?;
    Ok(())
}

pub(crate) fn update_label(
    conn: &Connection,
    table: &TableName,
    id: &ChoiceId,
    label: &str,
) -> Result<usize, InternalSqliteError> {
    let sql = format!(
        "UPDATE OR ABORT {} SET label = ?1 WHERE id = ?2",
        table.quoted()
    );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_id_and_label_become_a_choice() {
        let stored = StoredChoice {
            id: Some("a".into()),
            label: Some("A".into()),
        };
        let choice = stored.into_choice().unwrap();
        assert_eq!(choice.id().as_str(), "a");
        assert_eq!(choice.label().as_str(), "A");
    }

    #[test]
    fn invalid_row_reports_the_id_when_it_is_text() {
        let no_label = StoredChoice {
            id: Some("a".into()),
            label: None,
        };
        assert_eq!(
            no_label.into_choice().unwrap_err(),
            Some(ChoiceId::new("a"))
        );
        let no_id = StoredChoice {
            id: None,
            label: Some("A".into()),
        };
        assert_eq!(no_id.into_choice().unwrap_err(), None);
    }
}
