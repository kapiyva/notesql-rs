use rusqlite::Connection;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use notesql::choice::{Choice, ChoiceId};
use notesql::{
    CreateChoiceError, Database, DeleteChoiceError, GetChoicesError, RenameChoiceError,
    SqliteErrorKind,
};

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
fn choices_of_todo_status_are_listed() {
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
            id TEXT PRIMARY KEY NOT NULL,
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
    let Err(CreateChoiceError::Sqlite(e)) = db.create_choice("todo_status", "Open") else {
        panic!("create should fail");
    };
    assert_eq!(e.kind(), &SqliteErrorKind::UniqueViolation);
    let Err(RenameChoiceError::Sqlite(e)) =
        db.rename_choice("todo_status", &ChoiceId::new("done"), "Open")
    else {
        panic!("rename should fail");
    };
    assert_eq!(e.kind(), &SqliteErrorKind::UniqueViolation);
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
fn rename_waits_for_a_write_of_another_connection() {
    let (db, path) = open_todo("rename_busy");
    let (locked, wait_for_lock) = mpsc::channel();
    let writer = thread::spawn(move || {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "BEGIN IMMEDIATE; UPDATE todo_status SET label = 'Z' WHERE id = 'done';",
        )
        .unwrap();
        locked.send(()).unwrap();
        thread::sleep(Duration::from_millis(300));
        conn.execute_batch("COMMIT").unwrap();
    });
    wait_for_lock.recv().unwrap();
    let renamed = db.rename_choice("todo_status", &ChoiceId::new("open"), "Todo");
    writer.join().unwrap();
    assert_eq!(renamed.unwrap().label().as_str(), "Todo");
}

#[test]
fn rename_ignored_by_a_trigger_is_not_stored() {
    let path = db_path("rename_ignored");
    apply(
        &path,
        &[
            "CREATE TABLE c (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
           INSERT INTO c VALUES ('a', 'A');
           CREATE TRIGGER c_ignore BEFORE UPDATE ON c
             BEGIN SELECT RAISE(IGNORE); END;",
        ],
    );
    let db = Database::open(&path).unwrap();
    assert_eq!(
        db.rename_choice("c", &ChoiceId::new("a"), "B").unwrap_err(),
        RenameChoiceError::NotStored
    );
    assert_eq!(labels(&db.choices("c").unwrap()), ["A"]);
}

#[test]
fn rename_does_not_change_the_other_columns() {
    let path = db_path("rename_other_columns");
    apply(
        &path,
        &[
            "CREATE TABLE c (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL, extra TEXT);
           INSERT INTO c VALUES ('a', 'A', 'x'), ('b', 'B', 'y');",
        ],
    );
    let db = Database::open(&path).unwrap();
    db.rename_choice("c", &ChoiceId::new("a"), "Z").unwrap();
    let rows: String = query_one(
        &path,
        "SELECT group_concat(id || label || extra, ',') FROM (SELECT * FROM c ORDER BY id)",
    );
    assert_eq!(rows, "aZx,bBy");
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
    INSERT INTO todo_task_tag (owner, tag) VALUES ('t1', 'g1');";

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
            "CREATE TABLE kind (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
             CREATE TABLE item (id TEXT PRIMARY KEY NOT NULL, kind TEXT REFERENCES kind(id) ON DELETE RESTRICT);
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
        &["CREATE TABLE \"we\"\"ird order\" (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL)"],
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

#[test]
fn choices_are_ordered_by_label_then_id() {
    let path = db_path("order");
    apply(
        &path,
        &[
            "CREATE TABLE c (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
           INSERT INTO c VALUES ('b', 'X'), ('c', 'A'), ('a', 'X');",
        ],
    );
    let db = Database::open(&path).unwrap();
    let ids: Vec<String> = db
        .choices("c")
        .unwrap()
        .iter()
        .map(|c| c.id().to_string())
        .collect();
    assert_eq!(ids, ["c", "a", "b"]);
}

#[test]
fn operations_see_a_table_created_after_open() {
    let path = db_path("created_after_open");
    apply(&path, &["CREATE TABLE other (x)"]);
    let db = Database::open(&path).unwrap();
    apply(&path, &[TODO]);
    assert_eq!(
        labels(&db.choices("todo_status").unwrap()),
        ["Archived", "Done", "Open"]
    );
    db.create_choice("todo_tag", "new").unwrap();
}

#[test]
fn column_conflict_clause_still_reports_a_unique_violation() {
    for clause in ["IGNORE", "REPLACE"] {
        let path = db_path(&format!("on_conflict_{clause}"));
        apply(
            &path,
            &[&format!(
                "CREATE TABLE c (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL UNIQUE ON CONFLICT {clause});
                 INSERT INTO c VALUES ('a', 'A'), ('b', 'B');"
            )],
        );
        let db = Database::open(&path).unwrap();
        let Err(CreateChoiceError::Sqlite(e)) = db.create_choice("c", "A") else {
            panic!("{clause}: create should fail");
        };
        assert_eq!(e.kind(), &SqliteErrorKind::UniqueViolation, "{clause}");
        let Err(RenameChoiceError::Sqlite(e)) = db.rename_choice("c", &ChoiceId::new("b"), "A")
        else {
            panic!("{clause}: rename should fail");
        };
        assert_eq!(e.kind(), &SqliteErrorKind::UniqueViolation, "{clause}");
        assert_eq!(labels(&db.choices("c").unwrap()), ["A", "B"], "{clause}");
    }
}

#[test]
fn ignore_inside_a_trigger_becomes_an_error() {
    let path = db_path("trigger_ignore");
    apply(
        &path,
        &[
            "CREATE TABLE c (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
           CREATE TABLE log (k TEXT PRIMARY KEY);
           CREATE TRIGGER c_log AFTER INSERT ON c BEGIN INSERT OR IGNORE INTO log VALUES ('x'); END;
           INSERT INTO c VALUES ('a', 'A');",
        ],
    );
    let db = Database::open(&path).unwrap();
    let Err(CreateChoiceError::Sqlite(e)) = db.create_choice("c", "B") else {
        panic!("create should fail");
    };
    assert_eq!(e.code(), Some(1555));
    assert_eq!(labels(&db.choices("c").unwrap()), ["A"]);
}

#[test]
fn failing_trigger_leaves_no_partial_write() {
    let path = db_path("raise_fail");
    let trigger = |event: &str| {
        format!("CREATE TRIGGER c_{event} AFTER {event} ON c BEGIN SELECT RAISE(FAIL, 'no'); END;")
    };
    apply(
        &path,
        &[
            "CREATE TABLE c (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
             INSERT INTO c VALUES ('a', 'A');",
            &trigger("INSERT"),
            &trigger("UPDATE"),
            &trigger("DELETE"),
        ],
    );
    let db = Database::open(&path).unwrap();
    let a = ChoiceId::new("a");
    assert!(db.create_choice("c", "B").is_err());
    assert!(db.rename_choice("c", &a, "B").is_err());
    assert!(db.delete_choice("c", &a).is_err());
    assert_eq!(labels(&db.choices("c").unwrap()), ["A"]);
}

#[test]
fn create_and_rename_return_the_stored_label() {
    let path = db_path("trimmed");
    apply(
        &path,
        &["CREATE TABLE c (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
           CREATE TRIGGER c_ins AFTER INSERT ON c
             BEGIN UPDATE c SET label = trim(new.label) WHERE id = new.id; END;
           CREATE TRIGGER c_upd AFTER UPDATE OF label ON c
             BEGIN UPDATE c SET label = trim(new.label) WHERE id = new.id AND label <> trim(new.label); END;"],
    );
    let db = Database::open(&path).unwrap();
    let created = db.create_choice("c", "  Y ").unwrap();
    assert_eq!(created.label().as_str(), "Y");
    let renamed = db.rename_choice("c", created.id(), "  X  ").unwrap();
    assert_eq!(renamed.label().as_str(), "X");
    assert_eq!(labels(&db.choices("c").unwrap()), ["X"]);
}

#[test]
fn rename_returns_the_stored_id() {
    let path = db_path("nocase_id");
    apply(
        &path,
        &[
            "CREATE TABLE c (id TEXT PRIMARY KEY NOT NULL COLLATE NOCASE, label TEXT NOT NULL);
           INSERT INTO c VALUES ('abc', 'A');",
        ],
    );
    let db = Database::open(&path).unwrap();
    let renamed = db.rename_choice("c", &ChoiceId::new("ABC"), "B").unwrap();
    assert_eq!(renamed.id().as_str(), "abc");
}

#[test]
fn create_that_stores_nothing_is_not_stored() {
    let path = db_path("ignored_insert");
    apply(
        &path,
        &[
            "CREATE TABLE c (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
           CREATE TRIGGER c_skip BEFORE INSERT ON c WHEN new.label = ''
             BEGIN SELECT RAISE(IGNORE); END;",
        ],
    );
    let db = Database::open(&path).unwrap();
    assert_eq!(
        db.create_choice("c", "").unwrap_err(),
        CreateChoiceError::NotStored
    );
    assert!(db.choices("c").unwrap().is_empty());
}

#[test]
fn rename_that_changes_nothing_visible_is_not_stored() {
    let path = db_path("ignored_update");
    apply(
        &path,
        &[
            "CREATE TABLE c (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
           INSERT INTO c VALUES ('a', 'A');
           CREATE TRIGGER c_del AFTER UPDATE OF label ON c
             BEGIN DELETE FROM c WHERE id = new.id; END;",
        ],
    );
    let db = Database::open(&path).unwrap();
    assert_eq!(
        db.rename_choice("c", &ChoiceId::new("a"), "B").unwrap_err(),
        RenameChoiceError::NotStored
    );
    assert_eq!(labels(&db.choices("c").unwrap()), ["A"]);
}

#[test]
fn choices_reports_a_row_with_a_non_text_label() {
    let path = db_path("blob_label");
    apply(
        &path,
        &[
            "CREATE TABLE c (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
           INSERT INTO c VALUES ('a', 'A'), ('b', x'00ff');",
        ],
    );
    let db = Database::open(&path).unwrap();
    assert_eq!(
        db.choices("c").unwrap_err(),
        GetChoicesError::InvalidRow(Some(ChoiceId::new("b")))
    );
}

#[test]
fn choices_reports_a_row_with_a_non_text_id() {
    let path = db_path("blob_id");
    apply(
        &path,
        &[
            "CREATE TABLE c (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
           INSERT INTO c VALUES (x'00ff', 'A');",
        ],
    );
    let db = Database::open(&path).unwrap();
    assert_eq!(
        db.choices("c").unwrap_err(),
        GetChoicesError::InvalidRow(None)
    );
}

#[test]
fn table_with_a_nullable_id_is_not_a_choice_table() {
    let path = db_path("nullable_id");
    apply(
        &path,
        &["CREATE TABLE c (id TEXT PRIMARY KEY, label TEXT NOT NULL)"],
    );
    let db = Database::open(&path).unwrap();
    assert_eq!(
        db.choices("c").unwrap_err(),
        GetChoicesError::NotChoiceTable("c".into())
    );
}

#[test]
fn referenced_choice_without_on_delete_is_still_referenced() {
    let path = db_path("no_action");
    apply(
        &path,
        &[
            "CREATE TABLE kind (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
             CREATE TABLE item (id TEXT PRIMARY KEY NOT NULL, kind TEXT REFERENCES kind(id));
             INSERT INTO kind VALUES ('k', 'K');
             INSERT INTO item VALUES ('i', 'k');",
        ],
    );
    let db = Database::open(&path).unwrap();
    assert_eq!(
        db.delete_choice("kind", &ChoiceId::new("k")).unwrap_err(),
        DeleteChoiceError::StillReferenced
    );
    assert_eq!(labels(&db.choices("kind").unwrap()), ["K"]);
}
