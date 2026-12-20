use rusqlite::Connection;
use std::path::PathBuf;

use notesql::choice::{Choice, ChoiceId};
use notesql::{CreateChoiceError, Database, DeleteChoiceError, GetChoicesError, RenameChoiceError};

const TODO: &str = include_str!("fixtures/todo.sql");

fn db_path(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("choice_{name}.db"));
    let _ = std::fs::remove_file(&path);
    path
}

fn apply(path: &PathBuf, sqls: &[&str]) {
    let conn = Connection::open(path).unwrap();
    for sql in sqls {
        conn.execute_batch(sql).unwrap();
    }
}

fn query_one<T: rusqlite::types::FromSql>(path: &PathBuf, sql: &str) -> T {
    let conn = Connection::open(path).unwrap();
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
}

fn open_todo(name: &str) -> (Database, PathBuf) {
    let path = db_path(name);
    apply(&path, &[TODO]);
    (Database::open(&path).unwrap(), path)
}

fn labels(choices: &[Choice]) -> Vec<&str> {
    choices.iter().map(|c| c.label().as_str()).collect()
}

#[test]
fn choices_are_ordered_by_label() {
    let (db, _) = open_todo("list");
    let choices = db.choices("todo_status").unwrap();
    assert_eq!(labels(&choices), ["Archived", "Done", "Open"]);
    assert_eq!(choices[2].id().as_str(), "open");
}

#[test]
fn table_name_is_case_insensitive() {
    let (db, _) = open_todo("case");
    let choices = db.choices("TODO_STATUS").unwrap();
    assert_eq!(labels(&choices), ["Archived", "Done", "Open"]);
}

#[test]
fn every_operation_rejects_note_and_unknown_tables() {
    let (db, _) = open_todo("not_choice");
    let id = ChoiceId::new("open");
    for name in ["todo_task", "missing"] {
        let table = name.to_owned();
        assert_eq!(
            db.choices(name).unwrap_err(),
            GetChoicesError::NotChoiceTable(table.clone())
        );
        assert_eq!(
            db.create_choice(name, "x").unwrap_err(),
            CreateChoiceError::NotChoiceTable(table.clone())
        );
        assert_eq!(
            db.rename_choice(name, &id, "x").unwrap_err(),
            RenameChoiceError::NotChoiceTable(table.clone())
        );
        assert_eq!(
            db.delete_choice(name, &id).unwrap_err(),
            DeleteChoiceError::NotChoiceTable(table)
        );
    }
}

#[test]
fn created_choice_appears_in_list() {
    let (db, _) = open_todo("create");
    let created = db.create_choice("todo_tag", "work").unwrap();
    assert_eq!(created.label().as_str(), "work");
    assert_eq!(created.id().as_str().len(), 36);
    assert_eq!(db.choices("todo_tag").unwrap(), [created]);
}

#[test]
fn created_choice_gets_column_default() {
    let path = db_path("default");
    apply(
        &path,
        &["CREATE TABLE mood (
            id TEXT PRIMARY KEY,
            label TEXT NOT NULL,
            color TEXT DEFAULT 'gray'
        )"],
    );
    let db = Database::open(&path).unwrap();
    let created = db.create_choice("mood", "calm").unwrap();
    let sql = format!(
        "SELECT color FROM mood WHERE id = '{}'",
        created.id().as_str()
    );
    assert_eq!(query_one::<String>(&path, &sql), "gray");
}

#[test]
fn duplicate_label_is_a_unique_violation() {
    let (db, _) = open_todo("duplicate");
    let err = db.create_choice("todo_status", "Open").unwrap_err();
    let CreateChoiceError::Sqlite(err) = err else {
        panic!("unexpected {err:?}");
    };
    assert_eq!(err.code(), Some(2067));
}

#[test]
fn rename_changes_label() {
    let (db, _) = open_todo("rename");
    let id = ChoiceId::new("open");
    let renamed = db.rename_choice("todo_status", &id, "Todo").unwrap();
    assert_eq!(renamed.id(), &id);
    assert_eq!(renamed.label().as_str(), "Todo");
    assert_eq!(
        labels(&db.choices("todo_status").unwrap()),
        ["Archived", "Done", "Todo"]
    );
}

#[test]
fn rename_unknown_id_is_not_found() {
    let (db, _) = open_todo("rename_missing");
    let id = ChoiceId::new("nope");
    assert_eq!(
        db.rename_choice("todo_status", &id, "x").unwrap_err(),
        RenameChoiceError::ChoiceNotFound(id)
    );
}

#[test]
fn delete_removes_choice() {
    let (db, _) = open_todo("delete");
    db.delete_choice("todo_status", &ChoiceId::new("done"))
        .unwrap();
    assert_eq!(
        labels(&db.choices("todo_status").unwrap()),
        ["Archived", "Open"]
    );
}

#[test]
fn delete_unknown_id_is_not_found() {
    let (db, _) = open_todo("delete_missing");
    let id = ChoiceId::new("nope");
    assert_eq!(
        db.delete_choice("todo_status", &id).unwrap_err(),
        DeleteChoiceError::ChoiceNotFound(id)
    );
}

const TASK: &str = "INSERT INTO todo_task (id, body, created_at, updated_at, status)
    VALUES ('t1', 'b', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 'open');
    INSERT INTO todo_tag (id, label) VALUES ('g1', 'work');
    INSERT INTO todo_task_tag (task, tag) VALUES ('t1', 'g1');";

#[test]
fn deleting_status_nulls_reference_and_keeps_updated_at() {
    let path = db_path("set_null");
    apply(&path, &[TODO, TASK]);
    let db = Database::open(&path).unwrap();
    db.delete_choice("todo_status", &ChoiceId::new("open"))
        .unwrap();
    assert_eq!(
        query_one::<Option<String>>(&path, "SELECT status FROM todo_task"),
        None
    );
    assert_eq!(
        query_one::<String>(&path, "SELECT updated_at FROM todo_task"),
        "2026-01-01T00:00:00Z"
    );
}

#[test]
fn deleting_tag_cascades_to_junction_rows() {
    let path = db_path("cascade");
    apply(&path, &[TODO, TASK]);
    let db = Database::open(&path).unwrap();
    db.delete_choice("todo_tag", &ChoiceId::new("g1")).unwrap();
    assert_eq!(
        query_one::<i64>(&path, "SELECT count(*) FROM todo_task_tag"),
        0
    );
    assert_eq!(
        query_one::<String>(&path, "SELECT updated_at FROM todo_task"),
        "2026-01-01T00:00:00Z"
    );
}

#[test]
fn restricted_reference_blocks_delete() {
    let path = db_path("restrict");
    apply(
        &path,
        &[
            "CREATE TABLE kind (id TEXT PRIMARY KEY, label TEXT NOT NULL);
             CREATE TABLE item (id TEXT PRIMARY KEY, kind TEXT REFERENCES kind(id) ON DELETE RESTRICT);
             INSERT INTO kind VALUES ('k', 'K');
             INSERT INTO item VALUES ('i', 'k');",
        ],
    );
    let db = Database::open(&path).unwrap();
    let err = db.delete_choice("kind", &ChoiceId::new("k")).unwrap_err();
    assert!(matches!(err, DeleteChoiceError::Sqlite(_)), "{err:?}");
    assert_eq!(labels(&db.choices("kind").unwrap()), ["K"]);
}

#[test]
fn table_name_with_quote_space_and_keyword_works() {
    let path = db_path("weird");
    apply(
        &path,
        &["CREATE TABLE \"we\"\"ird order\" (id TEXT PRIMARY KEY, label TEXT NOT NULL)"],
    );
    let db = Database::open(&path).unwrap();
    let table = "we\"ird order";
    let created = db.create_choice(table, "a").unwrap();
    assert_eq!(db.choices(table).unwrap(), std::slice::from_ref(&created));
    let renamed = db.rename_choice(table, created.id(), "b").unwrap();
    assert_eq!(labels(&db.choices(table).unwrap()), ["b"]);
    db.delete_choice(table, renamed.id()).unwrap();
    assert!(db.choices(table).unwrap().is_empty());
}
