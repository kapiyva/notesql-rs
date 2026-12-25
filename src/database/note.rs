use super::{Database, connection};
use crate::error::{InternalSqliteError, SqliteError, SqliteErrorKind};
use crate::note::{self, NewNote, Note, NoteId, NotePatch};
use crate::schema::{NoteSchema, PropertyName, TableName};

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

    /// title が None のときは NULL を書き、カラムの DEFAULT は使わない
    pub fn create_note(&self, new: &NewNote) -> Result<Note, CreateNoteError> {
        let catalog = self.current_catalog()?;
        let table = new.schema().table();
        let schema = catalog
            .find_note_schema(table.as_str())
            .ok_or_else(|| CreateNoteError::NotNoteTable(table.clone()))?;
        // new を作ったあとに、スキーマが変わっていないかを確認する
        {
            let changed =
                NoteSchema::differing_properties(new.properties().keys(), new.schema(), schema);
            if !changed.is_empty() {
                return Err(CreateNoteError::SchemaChanged(changed));
            }
        }
        let id = NoteId::new(self.new_uuid()?);
        connection::with_savepoint(&self.conn, || {
            note::insert(&self.conn, &id, new)?;
            note::select_one(&self.conn, schema, &id)?.ok_or(CreateNoteError::NotStored)
        })
    }

    /// 空の patch では何も書かず、updated_at も進まない
    pub fn update_note(&self, id: &NoteId, patch: &NotePatch) -> Result<Note, UpdateNoteError> {
        let catalog = self.current_catalog()?;
        let table = patch.schema().table();
        let schema = catalog
            .find_note_schema(table.as_str())
            .ok_or_else(|| UpdateNoteError::NotNoteTable(table.clone()))?;
        // patch を作ったあとに、スキーマが変わっていないかを確認する
        {
            let changed =
                NoteSchema::differing_properties(patch.properties().keys(), patch.schema(), schema);
            if !changed.is_empty() {
                return Err(UpdateNoteError::SchemaChanged(changed));
            }
        }
        connection::with_savepoint(&self.conn, || {
            let not_found = || UpdateNoteError::NoteNotFound(id.clone());
            if patch.is_empty() {
                return note::select_one(&self.conn, schema, id)?.ok_or_else(not_found);
            }
            // 書き込みより先に読むと、ほかの接続の書き込みが終わるのを待たずに SQLITE_BUSY になる
            let updated = note::update(&self.conn, id, patch)?;
            match (updated, note::select_one(&self.conn, schema, id)?) {
                (0, None) => Err(not_found()),
                (0, Some(_)) | (_, None) => Err(UpdateNoteError::NotStored),
                (_, Some(note)) => Ok(note),
            }
        })
    }

    /// 参照は宣言された ON DELETE に従い、制約に違反すると何も消えない。ON DELETE RESTRICT の参照が残っているときは Sqlite になる
    pub fn delete_note(&self, table: &str, id: &NoteId) -> Result<(), DeleteNoteError> {
        let catalog = self.current_catalog()?;
        let schema = catalog
            .find_note_schema(table)
            .ok_or_else(|| DeleteNoteError::NotNoteTable(table.to_owned()))?;
        connection::with_savepoint(&self.conn, || {
            match note::delete(&self.conn, schema.table(), id)? {
                0 => Err(DeleteNoteError::NoteNotFound(id.clone())),
                _ => Ok(()),
            }
        })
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

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CreateNoteError {
    #[error("{0} is not a note table")]
    NotNoteTable(TableName),
    #[error("properties changed since the input was made: {}", join_names(.0))]
    SchemaChanged(Vec<PropertyName>),
    #[error("the written note could not be read back")]
    NotStored,
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for CreateNoteError {
    fn from(err: InternalSqliteError) -> Self {
        Self::Sqlite(err.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum UpdateNoteError {
    #[error("{0} is not a note table")]
    NotNoteTable(TableName),
    #[error("properties changed since the input was made: {}", join_names(.0))]
    SchemaChanged(Vec<PropertyName>),
    #[error("note {0} not found")]
    NoteNotFound(NoteId),
    #[error("the written note could not be read back")]
    NotStored,
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for UpdateNoteError {
    fn from(err: InternalSqliteError) -> Self {
        Self::Sqlite(err.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum DeleteNoteError {
    #[error("{0:?} is not a note table")]
    NotNoteTable(String),
    #[error("note {0} not found")]
    NoteNotFound(NoteId),
    #[error("the note is still referenced")]
    StillReferenced,
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for DeleteNoteError {
    fn from(err: InternalSqliteError) -> Self {
        let err = SqliteError::from(err);
        match err.kind() {
            SqliteErrorKind::ForeignKeyViolation => Self::StillReferenced,
            _ => Self::Sqlite(err),
        }
    }
}

fn join_names(names: &[PropertyName]) -> String {
    let names: Vec<&str> = names.iter().map(PropertyName::as_str).collect();
    names.join(", ")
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
                 CREATE TABLE task_tag (owner TEXT NOT NULL REFERENCES task(id), tag TEXT NOT NULL REFERENCES tag(id));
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
        assert!(selects.iter().any(|&i| statements[i].contains("task_tag")));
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
