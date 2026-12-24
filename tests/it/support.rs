use rusqlite::Connection;
use std::path::{Path, PathBuf};

use notesql::Database;
use notesql::choice::ChoiceId;
use notesql::note::{Note, NoteId, PropertyValue};

pub fn db_path(prefix: &str, name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{prefix}_{name}.db"));
    let _ = std::fs::remove_file(&path);
    path
}

pub fn apply(path: &Path, sqls: &[&str]) {
    let conn = Connection::open(path).unwrap();
    for sql in sqls {
        conn.execute_batch(sql).unwrap();
    }
}

pub fn open_with(prefix: &str, name: &str, sqls: &[&str]) -> (Database, PathBuf) {
    let path = db_path(prefix, name);
    apply(&path, sqls);
    (Database::open(&path).unwrap(), path)
}

pub fn value_of(note: &Note, name: &str) -> PropertyValue {
    let property = note
        .properties()
        .iter()
        .find(|p| p.name().as_str() == name)
        .unwrap();
    property.value().clone()
}

pub fn choices(ids: &[&str]) -> PropertyValue {
    PropertyValue::Choices(ids.iter().map(|id| ChoiceId::new(*id)).collect())
}

pub fn relations(ids: &[&str]) -> PropertyValue {
    PropertyValue::Relations(ids.iter().map(|id| NoteId::new(*id)).collect())
}
