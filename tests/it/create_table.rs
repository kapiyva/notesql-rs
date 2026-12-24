use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use notesql::catalog::TableName;
use notesql::{CreateChoiceTableError, CreateNoteTableError, Database};

use super::support;

fn db_path(name: &str) -> PathBuf {
    support::db_path("create_table", name)
}

fn empty(name: &str) -> (Database, PathBuf) {
    let path = db_path(name);
    (Database::create(&path).unwrap(), path)
}

fn open_with(name: &str, sqls: &[&str]) -> (Database, PathBuf) {
    support::open_with("create_table", name, sqls)
}

fn query<T: rusqlite::types::FromSql>(path: &Path, sql: &str) -> T {
    let conn = Connection::open(path).unwrap();
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
}

fn master(path: &Path) -> Vec<(String, String, Option<String>)> {
    let conn = Connection::open(path).unwrap();
    let mut stmt = conn
        .prepare("SELECT type, name, sql FROM sqlite_master ORDER BY type, name")
        .unwrap();
    stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn exec(path: &Path, sql: &str) -> rusqlite::Result<()> {
    Connection::open(path).unwrap().execute_batch(sql)
}

fn insert_note(path: &Path, table: &str, id: &str) {
    exec(
        path,
        &format!(
            "INSERT INTO \"{table}\" (id, body, created_at, updated_at) \
             VALUES ('{id}', '', '2000-01-01T00:00:00Z', '2000-01-01T00:00:00Z')"
        ),
    )
    .unwrap();
}

fn table_name(name: &str) -> TableName {
    TableName::new(name)
}

#[test]
fn created_tables_have_the_convention_columns_and_keys() {
    let (db, path) = empty("table_shapes");
    db.create_note_table("n").unwrap();
    db.create_choice_table("c").unwrap();

    exec(&path, "INSERT INTO c VALUES ('a', 'A')").unwrap();
    assert!(exec(&path, "INSERT INTO c VALUES ('a', 'B')").is_err());
    assert!(exec(&path, "INSERT INTO c VALUES (NULL, 'B')").is_err());
    assert!(exec(&path, "INSERT INTO c VALUES ('b', NULL)").is_err());

    insert_note(&path, "n", "a");
    let title_is_null: bool = query(&path, "SELECT title IS NULL FROM n");
    assert!(title_is_null);
    let insert = |values: &str| {
        exec(
            &path,
            &format!("INSERT INTO n (id, title, body, created_at, updated_at) VALUES {values}"),
        )
    };
    assert!(insert("('a', NULL, '', 'x', 'x')").is_err());
    assert!(insert("(NULL, NULL, '', 'x', 'x')").is_err());
    assert!(insert("('b', NULL, NULL, 'x', 'x')").is_err());
    assert!(insert("('b', NULL, '', NULL, 'x')").is_err());
    assert!(insert("('b', NULL, '', 'x', NULL)").is_err());
    assert!(insert("('b', 'title', '', 'x', 'x')").is_ok());
}

#[test]
fn table_name_collisions_are_rejected_without_changing_the_file() {
    let (db, path) = empty("name_exists");
    db.create_note_table("task").unwrap();
    db.create_choice_table("tag").unwrap();
    exec(
        &path,
        "CREATE VIEW v AS SELECT 1; CREATE INDEX i ON task(title); CREATE TABLE other (x);",
    )
    .unwrap();
    let before = master(&path);

    for name in ["task", "TASK", "Tag", "v", "V", "i", "other", "Other"] {
        assert_eq!(
            db.create_note_table(name),
            Err(CreateNoteTableError::NameExists(table_name(name))),
            "{name}"
        );
        assert_eq!(
            db.create_choice_table(name),
            Err(CreateChoiceTableError::NameExists(table_name(name))),
            "{name}"
        );
    }
    assert_eq!(
        db.create_note_table(""),
        Err(CreateNoteTableError::EmptyName)
    );
    assert_eq!(
        db.create_choice_table(""),
        Err(CreateChoiceTableError::EmptyName)
    );
    assert!(matches!(
        db.create_note_table("sqlite_notes"),
        Err(CreateNoteTableError::Sqlite(_))
    ));
    assert!(matches!(
        db.create_choice_table("sqlite_choices"),
        Err(CreateChoiceTableError::Sqlite(_))
    ));
    assert_eq!(master(&path), before);
}

#[test]
fn names_that_differ_only_in_non_ascii_case_do_not_collide() {
    let (db, _) = empty("non_ascii_case");
    db.create_note_table("É").unwrap();
    db.create_note_table("é").unwrap();
}

fn with_other_connection_writing<T>(path: PathBuf, action: impl FnOnce() -> T) -> T {
    let (locked, wait_for_lock) = mpsc::channel();
    let writer = thread::spawn(move || {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch("BEGIN IMMEDIATE; INSERT INTO lock_t VALUES (1);")
            .unwrap();
        locked.send(()).unwrap();
        thread::sleep(Duration::from_millis(300));
        conn.execute_batch("COMMIT").unwrap();
    });
    wait_for_lock.recv().unwrap();
    let result = action();
    writer.join().unwrap();
    result
}

#[test]
fn create_note_table_waits_for_a_write_of_another_connection() {
    let (db, path) = open_with("busy_table", &["CREATE TABLE lock_t (x)"]);
    let created = with_other_connection_writing(path, || db.create_note_table("task"));
    created.unwrap();
}

#[test]
fn create_choice_table_waits_for_a_write_of_another_connection() {
    let (db, path) = open_with("busy_choice_table", &["CREATE TABLE lock_t (x)"]);
    let created = with_other_connection_writing(path, || db.create_choice_table("tag"));
    created.unwrap();
}
