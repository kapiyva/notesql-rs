use rusqlite::Connection;
use std::path::{Path, PathBuf};

use notesql::note::NewNote;
use notesql::{Database, ExecuteSqlError, SqliteErrorKind};

use super::support;

const TODO: &str = include_str!("fixtures/todo.sql");
const DIARY: &str = include_str!("fixtures/diary.sql");

const REBUILD_TODO_TASK: &str = "
PRAGMA foreign_keys = OFF;
BEGIN;
CREATE TABLE todo_task_new (
    id           TEXT PRIMARY KEY NOT NULL,
    title        TEXT,
    body         TEXT NOT NULL,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL,
    status       TEXT REFERENCES todo_status(id) ON DELETE SET NULL,
    due_at       TEXT,
    completed_at TEXT,
    priority     INTEGER
);
INSERT INTO todo_task_new (id, title, body, created_at, updated_at, status, due_at, completed_at)
    SELECT id, title, body, created_at, updated_at, status, due_at, completed_at FROM todo_task;
DROP VIEW todo_open_view;
DROP TABLE todo_task;
ALTER TABLE todo_task_new RENAME TO todo_task;
COMMIT;
";

fn empty(name: &str) -> (Database, PathBuf) {
    let path = support::db_path("execute_sql", name);
    (Database::create(&path).unwrap(), path)
}

fn todo(name: &str) -> (Database, PathBuf) {
    support::open_with("execute_sql", name, &[TODO])
}

fn query<T: rusqlite::types::FromSql>(path: &Path, sql: &str) -> T {
    let conn = Connection::open(path).unwrap();
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
}

fn table_exists(path: &Path, name: &str) -> bool {
    query::<i64>(
        path,
        &format!("SELECT count(*) FROM sqlite_master WHERE name = '{name}'"),
    ) == 1
}

fn create_note(db: &Database, table: &str) {
    let catalog = db.catalog().unwrap();
    let new = NewNote::new(catalog.find_note_schema(table).unwrap(), None, "body");
    db.create_note(&new).unwrap();
}

fn assert_foreign_keys_enforced(db: &Database) {
    let err = db
        .execute_sql("INSERT INTO todo_task_tag (owner, tag) VALUES ('none', 'none')")
        .unwrap_err();
    let ExecuteSqlError::Sqlite(err) = err else {
        panic!("{err:?}")
    };
    assert_eq!(err.kind(), &SqliteErrorKind::ForeignKeyViolation);
}

#[test]
fn applies_formats_to_an_empty_file() {
    let (db, _) = empty("apply_formats");
    assert!(db.catalog().unwrap().note_schemas().is_empty());

    db.execute_sql(TODO).unwrap();
    assert!(
        db.catalog()
            .unwrap()
            .find_note_schema("todo_task")
            .is_some()
    );
    create_note(&db, "todo_task");

    db.execute_sql(DIARY).unwrap();
    assert!(
        db.catalog()
            .unwrap()
            .find_note_schema("diary_entry")
            .is_some()
    );
    create_note(&db, "diary_entry");
}

#[test]
fn reapplying_a_format_keeps_data_and_rebuilds_views() {
    let (db, path) = todo("reapply");
    create_note(&db, "todo_task");
    db.execute_sql("UPDATE todo_status SET label = 'Mine' WHERE id = 'open'")
        .unwrap();
    db.execute_sql(
        "DROP VIEW todo_open_view; CREATE VIEW todo_open_view AS SELECT id FROM todo_task",
    )
    .unwrap();

    db.execute_sql(TODO).unwrap();

    assert_eq!(query::<i64>(&path, "SELECT count(*) FROM todo_task"), 1);
    assert_eq!(
        query::<String>(&path, "SELECT label FROM todo_status WHERE id = 'open'"),
        "Mine"
    );
    assert!(
        query::<String>(
            &path,
            "SELECT sql FROM sqlite_master WHERE name = 'todo_open_view'"
        )
        .contains("due_at")
    );
}

#[test]
fn table_rebuild_keeps_rows_that_cascade_and_restores_foreign_keys() {
    let (db, path) = todo("rebuild");
    db.execute_sql(
        "INSERT INTO todo_tag (id, label) VALUES ('t', 'tag');
         INSERT INTO todo_task (id, body, created_at, updated_at) VALUES ('a', '', 'x', 'x');
         INSERT INTO todo_task_tag (owner, tag) VALUES ('a', 't');",
    )
    .unwrap();

    db.execute_sql(REBUILD_TODO_TASK).unwrap();

    assert_eq!(query::<i64>(&path, "SELECT count(*) FROM todo_task_tag"), 1);
    assert_eq!(query::<i64>(&path, "SELECT count(*) FROM todo_task"), 1);
    assert_foreign_keys_enforced(&db);
}

#[test]
fn failure_without_a_transaction_keeps_earlier_changes() {
    let (db, path) = empty("no_transaction");

    let err = db
        .execute_sql("CREATE TABLE a(x); INSERT INTO a VALUES (1); INSERT INTO missing VALUES (1);")
        .unwrap_err();

    assert!(matches!(err, ExecuteSqlError::Sqlite(_)));
    assert_eq!(query::<i64>(&path, "SELECT count(*) FROM a"), 1);
}

#[test]
fn failure_inside_a_transaction_rolls_everything_back() {
    let (db, path) = todo("rolled_back");

    let err = db
        .execute_sql("BEGIN; CREATE TABLE a(x); INSERT INTO missing VALUES (1);")
        .unwrap_err();

    assert!(matches!(err, ExecuteSqlError::Sqlite(_)));
    assert!(!table_exists(&path, "a"));
    create_note(&db, "todo_task");
    assert_eq!(query::<i64>(&path, "SELECT count(*) FROM todo_task"), 1);
}

#[test]
fn failure_after_disabling_foreign_keys_enables_them_again() {
    let (db, _) = todo("fk_after_failure");

    db.execute_sql("PRAGMA foreign_keys = OFF; BEGIN; INSERT INTO missing VALUES (1);")
        .unwrap_err();

    assert_foreign_keys_enforced(&db);
}

#[test]
fn a_transaction_left_open_is_rolled_back_and_reported() {
    let (db, path) = todo("unclosed");

    let err = db.execute_sql("BEGIN; CREATE TABLE a(x);").unwrap_err();

    assert_eq!(err, ExecuteSqlError::UnclosedTransaction);
    assert!(!table_exists(&path, "a"));
    create_note(&db, "todo_task");
    assert_eq!(query::<i64>(&path, "SELECT count(*) FROM todo_task"), 1);
    assert_foreign_keys_enforced(&db);
}

#[test]
fn statements_that_return_rows_are_allowed() {
    let (db, path) = todo("rows");

    db.execute_sql("SELECT 1; PRAGMA foreign_key_check; CREATE TABLE a(x); SELECT * FROM a;")
        .unwrap();

    assert!(table_exists(&path, "a"));
}
