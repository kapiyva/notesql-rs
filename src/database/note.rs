use super::{Database, connection};
use crate::error::{InternalSqliteError, SqliteError};
use crate::note::{self, Note, NoteId};

impl Database {
    pub fn note(&self, table: &str, id: &NoteId) -> Result<Option<Note>, GetNoteError> {
        let catalog = self.current_catalog()?;
        let schema = catalog
            .find_note_schema(table)
            .ok_or_else(|| GetNoteError::NotNoteTable(table.to_owned()))?;
        connection::with_savepoint(&self.conn, || Ok(note::select_one(&self.conn, schema, id)?))
    }

    /// updated_at の新しい順に並べ、同じ時刻の中は id の順にする。id が TEXT でないノートは含まない
    pub fn notes(&self, table: &str) -> Result<Vec<Note>, GetNotesError> {
        let catalog = self.current_catalog()?;
        let schema = catalog
            .find_note_schema(table)
            .ok_or_else(|| GetNotesError::NotNoteTable(table.to_owned()))?;
        connection::with_savepoint(&self.conn, || Ok(note::select_all(&self.conn, schema)?))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum GetNoteError {
    #[error("{0:?} is not a note table")]
    NotNoteTable(String),
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for GetNoteError {
    fn from(err: InternalSqliteError) -> Self {
        Self::Sqlite(err.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum GetNotesError {
    #[error("{0:?} is not a note table")]
    NotNoteTable(String),
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for GetNotesError {
    fn from(err: InternalSqliteError) -> Self {
        Self::Sqlite(err.into())
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::trace::{TraceEvent, TraceEventCodes};
    use std::sync::{Arc, Mutex};

    use super::*;

    fn traced_db() -> (Database, Arc<Mutex<Vec<String>>>) {
        let mut db = Database::create(":memory:").unwrap();
        db.conn
            .execute_batch(
                "CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
                 CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
                    created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
                 CREATE TABLE task_tag (task TEXT NOT NULL REFERENCES task(id), tag TEXT NOT NULL REFERENCES tag(id));
                 INSERT INTO task VALUES ('t1', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');",
            )
            .unwrap();
        db.notes("task").unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        let record = move |event: TraceEvent<'_>| {
            if let TraceEvent::Stmt(_, sql) = event {
                sink.lock().unwrap().push(sql.to_owned());
            }
        };
        db.conn
            .trace_v2(TraceEventCodes::SQLITE_TRACE_STMT, Some(record))
            .unwrap();
        (db, seen)
    }

    fn assert_selects_are_inside_the_savepoint(seen: &Mutex<Vec<String>>) {
        let statements = seen.lock().unwrap();
        let position = |sql: &str| statements.iter().position(|s| s == sql).unwrap();
        let (start, end) = (position("SAVEPOINT notesql"), position("RELEASE notesql"));
        let selects: Vec<usize> = (0..statements.len())
            .filter(|&i| statements[i].starts_with("SELECT"))
            .collect();
        assert!(!selects.is_empty());
        assert!(
            selects.iter().all(|&i| start < i && i < end),
            "{statements:?}"
        );
    }

    #[test]
    fn note_reads_inside_a_savepoint() {
        let (db, seen) = traced_db();
        db.note("task", &NoteId::new("t1")).unwrap();
        assert_selects_are_inside_the_savepoint(&seen);
    }

    #[test]
    fn notes_reads_inside_a_savepoint() {
        let (db, seen) = traced_db();
        db.notes("task").unwrap();
        assert_selects_are_inside_the_savepoint(&seen);
    }
}
