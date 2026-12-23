use rusqlite::Connection;
use std::path::PathBuf;

use notesql::choice::ChoiceId;
use notesql::note::{Note, NoteId, Property, PropertyValue, Scalar};
use notesql::scalar::{Date, FormattedText, Number, Timestamp};
use notesql::{Database, GetNoteError, GetNotesError};

const TODO: &str = include_str!("fixtures/todo.sql");
const DIARY: &str = include_str!("fixtures/diary.sql");

const NOTE_COLUMNS: &str = "id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
    created_at TEXT NOT NULL, updated_at TEXT NOT NULL";

fn db_path(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("note_{name}.db"));
    let _ = std::fs::remove_file(&path);
    path
}

fn apply(path: &PathBuf, sqls: &[&str]) {
    let conn = Connection::open(path).unwrap();
    for sql in sqls {
        conn.execute_batch(sql).unwrap();
    }
}

fn open_with(name: &str, sqls: &[&str]) -> Database {
    let path = db_path(name);
    apply(&path, sqls);
    Database::open(&path).unwrap()
}

fn ts(text: &str) -> FormattedText<Timestamp> {
    FormattedText::Valid(Timestamp::new(text).unwrap())
}

fn raw<T>(text: &FormattedText<T>) -> Option<&str> {
    match text {
        FormattedText::Malformed { raw, .. } => Some(raw),
        _ => None,
    }
}

fn property<'a>(note: &'a Note, name: &str) -> &'a Property {
    note.properties()
        .iter()
        .find(|p| p.name().as_str() == name)
        .unwrap()
}

fn raw_of_value(note: &Note, name: &str) -> Option<String> {
    match property(note, name).value() {
        PropertyValue::Scalar(Some(Scalar::Timestamp(text))) => raw(text).map(str::to_owned),
        PropertyValue::Scalar(Some(Scalar::Date(text))) => raw(text).map(str::to_owned),
        other => panic!("unexpected {other:?}"),
    }
}

fn note_with_id<'a>(notes: &'a [Note], id: &str) -> &'a Note {
    notes.iter().find(|note| note.id().as_str() == id).unwrap()
}

fn value_of(note: &Note, name: &str) -> PropertyValue {
    property(note, name).value().clone()
}

fn choices(values: &[&str]) -> PropertyValue {
    PropertyValue::Choices(values.iter().map(|v| ChoiceId::new(*v)).collect())
}

fn relations(values: &[&str]) -> PropertyValue {
    PropertyValue::Relations(values.iter().map(|v| NoteId::new(*v)).collect())
}

fn plain_task_sql(extra_columns: &str) -> String {
    format!("CREATE TABLE task ({NOTE_COLUMNS}{extra_columns});")
}

#[test]
fn todo_notes_have_all_property_kinds_in_schema_order() {
    let db = open_with(
        "todo",
        &[
            TODO,
            "INSERT INTO todo_task VALUES
                ('t1', 'Write', 'body', '2026-12-01T00:00:00Z', '2026-12-02T00:00:00Z',
                 'open', '2026-12-10T09:00:00Z', NULL);
             INSERT INTO todo_tag VALUES ('work', 'Work'), ('home', 'Home');
             INSERT INTO todo_task_tag VALUES ('t1', 'work'), ('t1', 'home');",
        ],
    );
    let note = db.note("todo_task", &NoteId::new("t1")).unwrap().unwrap();
    assert_eq!(note.id().as_str(), "t1");
    assert_eq!(note.title().map(|t| t.as_str()), Some("Write"));
    assert_eq!(note.body().as_str(), "body");
    assert_eq!(note.created_at(), &ts("2026-12-01T00:00:00Z"));
    assert_eq!(note.updated_at(), &ts("2026-12-02T00:00:00Z"));
    let names: Vec<&str> = note
        .properties()
        .iter()
        .map(|p| p.name().as_str())
        .collect();
    assert_eq!(names, ["status", "due_at", "completed_at", "tag"]);
    assert_eq!(
        value_of(&note, "status"),
        PropertyValue::Choice(Some(ChoiceId::new("open")))
    );
    assert_eq!(
        value_of(&note, "due_at"),
        PropertyValue::Scalar(Some(Scalar::Timestamp(ts("2026-12-10T09:00:00Z"))))
    );
    assert_eq!(value_of(&note, "completed_at"), PropertyValue::Scalar(None));
    assert_eq!(value_of(&note, "tag"), choices(&["home", "work"]));
}

#[test]
fn diary_entry_reads_date_text_and_tags() {
    let db = open_with(
        "diary",
        &[
            DIARY,
            "INSERT INTO diary_entry VALUES
                ('e1', NULL, 'dear', '2026-12-01T00:00:00Z', '2026-12-01T00:00:00Z',
                 '2026-12-01', 'calm'),
                ('e2', NULL, 'dear', '2026-12-02T00:00:00Z', '2026-12-02T00:00:00Z',
                 '12/02/2026', 5);
             INSERT INTO diary_tag VALUES ('t', 'T');
             INSERT INTO diary_entry_tag VALUES ('e2', 't');",
        ],
    );
    let notes = db.notes("diary_entry").unwrap();
    let e1 = note_with_id(&notes, "e1");
    let e2 = note_with_id(&notes, "e2");
    assert_eq!(e1.title(), None);
    let date = Date::new("2026-12-01").unwrap();
    assert_eq!(
        value_of(e1, "entry_date"),
        PropertyValue::Scalar(Some(Scalar::Date(FormattedText::Valid(date))))
    );
    assert_eq!(
        value_of(e1, "mood"),
        PropertyValue::Scalar(Some(Scalar::Text("calm".into())))
    );
    assert_eq!(value_of(e1, "tag"), choices(&[]));
    assert_eq!(
        raw_of_value(e2, "entry_date").as_deref(),
        Some("12/02/2026")
    );
    assert_eq!(
        value_of(e2, "mood"),
        PropertyValue::Scalar(Some(Scalar::Text("5".into())))
    );
    assert_eq!(value_of(e2, "tag"), choices(&["t"]));
}

#[test]
fn relations_self_links_and_junctions_between_note_tables() {
    let db = open_with(
        "relations",
        &[
            &format!("CREATE TABLE project ({NOTE_COLUMNS});"),
            &plain_task_sql(", owner TEXT REFERENCES project(id) ON DELETE SET NULL"),
            "CREATE TABLE task_link (
                task TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE,
                related TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE
             );
             CREATE TABLE task_project (
                task TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE,
                project TEXT NOT NULL REFERENCES project(id) ON DELETE CASCADE
             );
             INSERT INTO project VALUES
                ('p1', 'P1', '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                ('p2', 'P2', '', '2026-01-02T00:00:00Z', '2026-01-01T00:00:00Z');
             INSERT INTO task VALUES
                ('a', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 'p1'),
                ('b', NULL, '', '2026-01-02T00:00:00Z', '2026-01-01T00:00:00Z', NULL),
                ('c', NULL, '', '2026-01-03T00:00:00Z', '2026-01-01T00:00:00Z', NULL);
             INSERT INTO task_link VALUES ('a', 'c'), ('a', 'b'), ('b', 'c');
             INSERT INTO task_project VALUES ('a', 'p2'), ('a', 'p1'), ('c', 'p1');",
        ],
    );
    let tasks = db.notes("task").unwrap();
    let names: Vec<&str> = tasks[0]
        .properties()
        .iter()
        .map(|p| p.name().as_str())
        .collect();
    assert_eq!(names, ["owner", "related", "task", "project"]);
    let [a, b, c] = &tasks[..] else {
        panic!("three tasks")
    };
    assert_eq!(
        value_of(a, "owner"),
        PropertyValue::Relation(Some(NoteId::new("p1")))
    );
    assert_eq!(value_of(b, "owner"), PropertyValue::Relation(None));
    assert_eq!(value_of(a, "related"), relations(&["b", "c"]));
    assert_eq!(value_of(b, "related"), relations(&["c"]));
    assert_eq!(value_of(c, "related"), relations(&[]));
    assert_eq!(value_of(a, "task"), relations(&[]));
    assert_eq!(value_of(b, "task"), relations(&["a"]));
    assert_eq!(value_of(c, "task"), relations(&["a", "b"]));
    assert_eq!(value_of(a, "project"), relations(&["p1", "p2"]));
    assert_eq!(value_of(b, "project"), relations(&[]));
    assert_eq!(value_of(c, "project"), relations(&["p1"]));

    let projects = db.notes("project").unwrap();
    assert_eq!(value_of(&projects[0], "task"), relations(&["a", "c"]));
    assert_eq!(value_of(&projects[1], "task"), relations(&["a"]));
}

#[test]
fn multi_values_are_grouped_per_note_when_read_one_by_one_or_all() {
    let db = open_with(
        "grouping",
        &[
            TODO,
            "INSERT INTO todo_task VALUES
                ('t1', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL, NULL, NULL),
                ('t2', NULL, '', '2026-01-02T00:00:00Z', '2026-01-01T00:00:00Z', NULL, NULL, NULL);
             INSERT INTO todo_tag VALUES ('x', 'X'), ('y', 'Y'), ('z', 'Z');
             INSERT INTO todo_task_tag VALUES ('t2', 'z'), ('t1', 'y'), ('t1', 'x'), ('t2', 'x');",
        ],
    );
    let all = db.notes("todo_task").unwrap();
    assert_eq!(value_of(&all[0], "tag"), choices(&["x", "y"]));
    assert_eq!(value_of(&all[1], "tag"), choices(&["x", "z"]));
    for note in &all {
        let one = db.note("todo_task", note.id()).unwrap().unwrap();
        assert_eq!(&one, note);
    }
}

#[test]
fn notes_are_ordered_by_updated_at_newest_first_then_id() {
    let db = open_with(
        "order",
        &[
            &plain_task_sql(""),
            "INSERT INTO task VALUES
                ('b', NULL, '', '2026-01-01T00:00:00Z', '2026-01-02T00:00:00Z'),
                ('d', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                ('a', NULL, '', '2026-01-01T00:00:00Z', '2026-01-02T00:00:00Z'),
                ('c', NULL, '', '2026-01-01T00:00:00Z', '2026-01-03T00:00:00Z');",
        ],
    );
    let notes = db.notes("task").unwrap();
    let order: Vec<&str> = notes.iter().map(|note| note.id().as_str()).collect();
    assert_eq!(order, ["c", "a", "b", "d"]);
}

#[test]
fn timestamps_not_in_the_convention_form_are_malformed() {
    let db = open_with(
        "malformed",
        &[
            &plain_task_sql(", due_at"),
            "INSERT INTO task VALUES
                ('a', NULL, '', datetime('now'), '1700000000', 1700000000),
                ('b', NULL, '', '2026-01-02T00:00:00Z', '2026-01-02T00:00:00Z', 1.5);",
        ],
    );
    let a = db.note("task", &NoteId::new("a")).unwrap().unwrap();
    let b = db.note("task", &NoteId::new("b")).unwrap().unwrap();
    let FormattedText::Malformed { raw: created, .. } = a.created_at() else {
        panic!("datetime('now') is not in the convention form");
    };
    assert_eq!(created.len(), "2026-12-22 10:00:00".len());
    assert_eq!(raw(a.updated_at()), Some("1700000000"));
    assert_eq!(raw_of_value(&a, "due_at").as_deref(), Some("1700000000"));
    assert_eq!(raw_of_value(&b, "due_at").as_deref(), Some("1.5"));
}

#[test]
fn blobs_in_timestamp_columns_are_read_as_lossy_text() {
    let db = open_with(
        "blob_timestamp",
        &[
            &plain_task_sql(", due_at"),
            "INSERT INTO task VALUES
                ('a', NULL, '', CAST('2026-01-01T00:00:00Z' AS BLOB), x'61ff',
                 CAST('2026-01-02T00:00:00Z' AS BLOB)),
                ('b', NULL, '', '2026-01-02T00:00:00Z', '2026-01-01T00:00:00Z', x'62ff');",
        ],
    );
    let a = db.note("task", &NoteId::new("a")).unwrap().unwrap();
    let b = db.note("task", &NoteId::new("b")).unwrap().unwrap();
    assert_eq!(a.created_at(), &ts("2026-01-01T00:00:00Z"));
    assert_eq!(raw(a.updated_at()), Some("a\u{fffd}"));
    assert_eq!(
        value_of(&a, "due_at"),
        PropertyValue::Scalar(Some(Scalar::Timestamp(ts("2026-01-02T00:00:00Z"))))
    );
    assert_eq!(raw_of_value(&b, "due_at").as_deref(), Some("b\u{fffd}"));
}

#[test]
fn other_columns_follow_the_storage_class() {
    let db = open_with(
        "storage_class",
        &[
            &plain_task_sql(", count INTEGER, ratio REAL, memo TEXT, raw BLOB, anything"),
            "INSERT INTO task VALUES
                ('a', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z',
                 3, 1.5, 'hi', x'0102', 7),
                ('b', NULL, '', '2026-01-02T00:00:00Z', '2026-01-01T00:00:00Z',
                 NULL, NULL, NULL, NULL, NULL);",
        ],
    );
    let notes = db.notes("task").unwrap();
    let a = note_with_id(&notes, "a");
    let b = note_with_id(&notes, "b");
    let some = |value| PropertyValue::Scalar(Some(value));
    assert_eq!(
        value_of(a, "count"),
        some(Scalar::Number(Number::integer(3)))
    );
    assert_eq!(
        value_of(a, "ratio"),
        some(Scalar::Number(Number::real(1.5).unwrap()))
    );
    assert_eq!(value_of(a, "memo"), some(Scalar::Text("hi".into())));
    assert_eq!(value_of(a, "raw"), some(Scalar::Blob(vec![1, 2])));
    assert_eq!(
        value_of(a, "anything"),
        some(Scalar::Number(Number::integer(7)))
    );
    for name in ["count", "ratio", "memo", "raw", "anything"] {
        assert_eq!(value_of(b, name), PropertyValue::Scalar(None), "{name}");
    }
}

#[test]
fn non_text_single_references_are_none() {
    let db = open_with(
        "non_text_single",
        &[
            "CREATE TABLE kind (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);",
            &plain_task_sql(
                ", kind REFERENCES kind(id) ON DELETE SET NULL,
                 parent REFERENCES task(id) ON DELETE SET NULL",
            ),
            "INSERT INTO task VALUES
                ('a', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 5, 1.5),
                ('b', NULL, '', '2026-01-02T00:00:00Z', '2026-01-01T00:00:00Z', x'00', x'01');",
        ],
    );
    for note in db.notes("task").unwrap() {
        assert_eq!(value_of(&note, "kind"), PropertyValue::Choice(None));
        assert_eq!(value_of(&note, "parent"), PropertyValue::Relation(None));
    }
}

#[test]
fn non_text_multi_values_are_left_out_of_the_list() {
    let db = open_with(
        "non_text_multi",
        &[
            "CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);",
            &plain_task_sql(""),
            "CREATE TABLE task_tag (
                task REFERENCES task(id) ON DELETE CASCADE,
                tag REFERENCES tag(id) ON DELETE CASCADE
             );
             CREATE TABLE task_link (
                task REFERENCES task(id) ON DELETE CASCADE,
                related REFERENCES task(id) ON DELETE CASCADE
             );
             INSERT INTO task VALUES
                ('a', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                ('b', NULL, '', '2026-01-02T00:00:00Z', '2026-01-01T00:00:00Z');
             INSERT INTO task_tag VALUES ('a', 'x'), ('a', x'00'), ('a', 7), ('a', 'y'), ('b', 'z');
             INSERT INTO task_link VALUES ('a', 'b'), ('a', x'00'), ('b', 1.5);",
        ],
    );
    let notes = db.notes("task").unwrap();
    let a = note_with_id(&notes, "a");
    let b = note_with_id(&notes, "b");
    assert_eq!(value_of(a, "tag"), choices(&["x", "y"]));
    assert_eq!(value_of(a, "related"), relations(&["b"]));
    assert_eq!(value_of(b, "tag"), choices(&["z"]));
    assert_eq!(value_of(b, "related"), relations(&[]));
    let one = db.note("task", &NoteId::new("a")).unwrap().unwrap();
    assert_eq!(&one, a);
}

#[test]
fn note_with_a_blob_id_is_left_out_of_notes() {
    let db = open_with(
        "blob_id",
        &[
            &plain_task_sql(""),
            "INSERT INTO task VALUES
                ('a', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                (x'00', NULL, '', '2026-01-02T00:00:00Z', '2026-01-01T00:00:00Z'),
                ('c', NULL, '', '2026-01-03T00:00:00Z', '2026-01-01T00:00:00Z');",
        ],
    );
    let notes = db.notes("task").unwrap();
    let order: Vec<&str> = notes.iter().map(|note| note.id().as_str()).collect();
    assert_eq!(order, ["a", "c"]);
}

#[test]
fn blob_title_and_body_are_read_as_lossy_text() {
    let db = open_with(
        "blob_title",
        &[
            &plain_task_sql(""),
            "INSERT INTO task VALUES
                ('t', x'41ff', CAST('ok' AS BLOB), '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                ('b', NULL, x'62ff', '2026-01-02T00:00:00Z', '2026-01-01T00:00:00Z');",
        ],
    );
    let t = db.note("task", &NoteId::new("t")).unwrap().unwrap();
    assert_eq!(t.title().map(|t| t.as_str()), Some("A\u{fffd}"));
    assert_eq!(t.body().as_str(), "ok");
    let b = db.note("task", &NoteId::new("b")).unwrap().unwrap();
    assert_eq!(b.body().as_str(), "b\u{fffd}");
}

#[test]
fn missing_id_is_none() {
    let db = open_with("missing", &[TODO]);
    assert_eq!(db.note("todo_task", &NoteId::new("nope")).unwrap(), None);
    assert_eq!(db.notes("todo_task").unwrap(), []);
}

#[test]
fn choice_and_unknown_tables_are_not_note_tables() {
    let db = open_with("not_note", &[TODO]);
    for name in ["todo_status", "missing"] {
        let table = name.to_owned();
        assert_eq!(
            db.notes(name).unwrap_err(),
            GetNotesError::NotNoteTable(table.clone())
        );
        assert_eq!(
            db.note(name, &NoteId::new("open")).unwrap_err(),
            GetNoteError::NotNoteTable(table)
        );
    }
}

#[test]
fn table_name_is_case_insensitive() {
    let db = open_with(
        "case",
        &[
            TODO,
            "INSERT INTO todo_task (id, body, created_at, updated_at)
                VALUES ('t1', '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');",
        ],
    );
    assert_eq!(db.notes("TODO_Task").unwrap().len(), 1);
    assert!(db.note("TODO_TASK", &NoteId::new("t1")).unwrap().is_some());
}

#[test]
fn notes_see_a_table_created_after_open() {
    let path = db_path("after_open");
    apply(&path, &[TODO]);
    let db = Database::open(&path).unwrap();
    assert_eq!(
        db.notes("later").unwrap_err(),
        GetNotesError::NotNoteTable("later".into())
    );
    apply(
        &path,
        &[
            &format!("CREATE TABLE later ({NOTE_COLUMNS});"),
            "INSERT INTO later VALUES ('l', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');",
        ],
    );
    assert_eq!(db.notes("later").unwrap().len(), 1);
}

#[test]
fn identifiers_that_need_quoting_are_read() {
    let db = open_with(
        "quoting",
        &[
            "CREATE TABLE \"tag table\" (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
             CREATE TABLE \"my note\" (
                id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL, \"due date_at\" TEXT
             );
             CREATE TABLE \"my link\" (
                \"the note\" TEXT NOT NULL REFERENCES \"my note\"(id) ON DELETE CASCADE,
                \"the tag\" TEXT NOT NULL REFERENCES \"tag table\"(id) ON DELETE CASCADE
             );
             INSERT INTO \"tag table\" VALUES ('x', 'X');
             INSERT INTO \"my note\" VALUES
                ('n', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL);
             INSERT INTO \"my link\" VALUES ('n', 'x');",
        ],
    );
    let notes = db.notes("my note").unwrap();
    assert_eq!(value_of(&notes[0], "the tag"), choices(&["x"]));
}

#[test]
fn junction_rows_match_the_note_id_with_its_collation() {
    let db = open_with(
        "nocase_junction",
        &[
            "CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
             CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL COLLATE NOCASE, title TEXT,
                body TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
             CREATE TABLE task_tag (
                task TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE,
                tag TEXT NOT NULL REFERENCES tag(id) ON DELETE CASCADE
             );
             INSERT INTO tag VALUES ('a', 'A'), ('b', 'B');
             INSERT INTO task VALUES ('t1', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
             INSERT INTO task_tag VALUES ('T1', 'a'), ('t1', 'b');",
        ],
    );
    for id in ["T1", "t1"] {
        let note = db.note("task", &NoteId::new(id)).unwrap().unwrap();
        assert_eq!(value_of(&note, "tag"), choices(&["a", "b"]), "{id}");
    }
    let all = db.notes("task").unwrap();
    assert_eq!(value_of(&all[0], "tag"), choices(&["a", "b"]));
}

#[test]
fn multi_value_order_does_not_depend_on_another_propertys_collation() {
    let db = open_with(
        "junction_order",
        &[
            "CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
             CREATE TABLE tag_nocase (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);",
            &plain_task_sql(""),
            "CREATE TABLE task_nocase (
                task TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE,
                tag_nocase TEXT NOT NULL COLLATE NOCASE REFERENCES tag_nocase(id) ON DELETE CASCADE
             );
             CREATE TABLE task_tag (
                task TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE,
                tag TEXT NOT NULL REFERENCES tag(id) ON DELETE CASCADE
             );
             INSERT INTO task VALUES
                ('t', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
             INSERT INTO task_nocase VALUES ('t', 'a');
             INSERT INTO task_tag VALUES ('t', 'a'), ('t', 'B');",
        ],
    );
    let note = db.note("task", &NoteId::new("t")).unwrap().unwrap();
    assert_eq!(value_of(&note, "tag"), choices(&["B", "a"]));
}

#[test]
fn junction_rows_with_an_integer_owner_are_left_out() {
    let db = open_with(
        "integer_owner",
        &[
            "CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);",
            &plain_task_sql(""),
            "CREATE TABLE task_tag (
                task INTEGER NOT NULL REFERENCES task(id) ON DELETE CASCADE,
                tag TEXT NOT NULL REFERENCES tag(id) ON DELETE CASCADE
             );
             INSERT INTO task VALUES (1, NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
             INSERT INTO task_tag VALUES (1, 'x');",
        ],
    );
    let notes = db.notes("task").unwrap();
    assert_eq!(value_of(&notes[0], "tag"), choices(&[]));
    let one = db.note("task", &NoteId::new("1")).unwrap().unwrap();
    assert_eq!(value_of(&one, "tag"), choices(&[]));
}

#[test]
fn note_table_with_mixed_case_fixed_columns_is_read() {
    let db = open_with(
        "upper_columns",
        &[
            "CREATE TABLE task (ID TEXT PRIMARY KEY NOT NULL, Title TEXT, BODY TEXT NOT NULL,
                Created_At TEXT NOT NULL, Updated_At TEXT NOT NULL, due_at TEXT);
             INSERT INTO task VALUES
                ('t1', 'Write', 'body', '2026-12-01T00:00:00Z', '2026-12-02T00:00:00Z', NULL);",
        ],
    );
    let notes = db.notes("task").unwrap();
    let one = db.note("task", &NoteId::new("t1")).unwrap().unwrap();
    assert_eq!(notes.as_slice(), std::slice::from_ref(&one));
    assert_eq!(one.title().map(|t| t.as_str()), Some("Write"));
    assert_eq!(one.body().as_str(), "body");
    assert_eq!(one.created_at(), &ts("2026-12-01T00:00:00Z"));
    assert_eq!(one.updated_at(), &ts("2026-12-02T00:00:00Z"));
    let names: Vec<&str> = one.properties().iter().map(|p| p.name().as_str()).collect();
    assert_eq!(names, ["due_at"]);
}

#[test]
fn column_and_junction_that_differ_only_in_case_cancel_each_other() {
    let db = open_with(
        "tag_case",
        &[
            "CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);",
            &plain_task_sql(", Tag TEXT"),
            "CREATE TABLE task_tag (
                task TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE,
                tag TEXT NOT NULL REFERENCES tag(id) ON DELETE CASCADE
             );
             INSERT INTO task VALUES
                ('t', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 'x');",
        ],
    );
    let note = db.note("task", &NoteId::new("t")).unwrap().unwrap();
    assert!(note.properties().is_empty());
}
