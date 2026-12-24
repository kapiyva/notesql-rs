use rusqlite::Connection;
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use notesql::catalog::{PropertyName, TableName};
use notesql::choice::ChoiceId;
use notesql::note::{
    NewNote, Note, NoteId, NotePatch, PropertyValue, Scalar, SetPropertyError, Title,
};
use notesql::scalar::{Date, FormattedText, Number, Timestamp};
use notesql::{CreateNoteError, Database, DeleteNoteError, SqliteErrorKind, UpdateNoteError};

use super::support::{self, apply as apply_all, choices, relations, value_of};

const TODO: &str = include_str!("fixtures/todo.sql");
const DIARY: &str = include_str!("fixtures/diary.sql");

const ALL_KINDS: &str = "
    CREATE TABLE status (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
    CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
    CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, title TEXT DEFAULT 'default title',
        body TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
        due_at TEXT, due_date TEXT, memo TEXT DEFAULT 'default memo', score REAL, anything,
        state TEXT REFERENCES status(id), parent TEXT REFERENCES task(id));
    CREATE TABLE task_tag (task TEXT NOT NULL REFERENCES task(id),
        tag TEXT NOT NULL REFERENCES tag(id));
    CREATE TABLE task_link (task TEXT NOT NULL REFERENCES task(id),
        related TEXT NOT NULL REFERENCES task(id));
    INSERT INTO status VALUES ('open', 'Open');
    INSERT INTO tag VALUES ('a', 'A'), ('b', 'B');
    INSERT INTO task VALUES ('p1', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z',
        NULL, NULL, NULL, NULL, NULL, NULL, NULL);";

fn open_with(name: &str, sqls: &[&str]) -> (Database, std::path::PathBuf) {
    support::open_with("note_write", name, sqls)
}

fn query<T: rusqlite::types::FromSql>(path: &Path, sql: &str) -> T {
    let conn = Connection::open(path).unwrap();
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
}

fn scalar(scalar: Scalar) -> PropertyValue {
    PropertyValue::Scalar(Some(scalar))
}

fn choice(id: &str) -> PropertyValue {
    PropertyValue::Choice(Some(ChoiceId::new(id)))
}

fn relation(id: &str) -> PropertyValue {
    PropertyValue::Relation(Some(NoteId::new(id)))
}

fn count(path: &Path, table: &str) -> i64 {
    query(path, &format!("SELECT count(*) FROM \"{table}\""))
}

fn task_ids(path: &Path) -> String {
    query(
        path,
        "SELECT group_concat(id) FROM (SELECT id FROM task ORDER BY id)",
    )
}

fn new_note(db: &Database, table: &str, title: Option<&str>, body: &str) -> NewNote {
    let catalog = db.catalog().unwrap();
    NewNote::new(catalog.find_note_schema(table).unwrap(), title, body)
}

fn apply(path: &Path, sql: &str) {
    apply_all(path, &[sql]);
}

#[test]
fn creates_a_todo_task_with_every_kind_of_property() {
    let (db, path) = open_with("todo", &[TODO]);
    db.create_choice("todo_tag", "work").unwrap();
    let tag = db.choices("todo_tag").unwrap().remove(0);
    let due = Timestamp::new("2026-12-24T09:00:00Z").unwrap();
    let new = new_note(&db, "todo_task", Some("買い物"), "牛乳")
        .set("status", choice("open"))
        .unwrap()
        .set(
            "due_at",
            scalar(Scalar::Timestamp(FormattedText::Valid(due.clone()))),
        )
        .unwrap()
        .set("tag", choices(&[tag.id().as_str()]))
        .unwrap();

    let note = db.create_note(&new).unwrap();

    assert_eq!(note.title().map(Title::as_str), Some("買い物"));
    assert_eq!(note.body().as_str(), "牛乳");
    assert_eq!(
        value_of(&note, "status"),
        PropertyValue::Choice(Some(ChoiceId::new("open")))
    );
    assert_eq!(
        value_of(&note, "due_at"),
        PropertyValue::Scalar(Some(Scalar::Timestamp(FormattedText::Valid(due))))
    );
    assert_eq!(value_of(&note, "completed_at"), PropertyValue::Scalar(None));
    assert_eq!(
        value_of(&note, "tag"),
        PropertyValue::Choices(vec![tag.id().clone()])
    );
    assert_eq!(db.note("todo_task", note.id()).unwrap(), Some(note.clone()));
    assert_eq!(count(&path, "todo_task_tag"), 1);
}

#[test]
fn creates_a_todo_task_from_strings_only() {
    let (db, _) = open_with("todo_strings", &[TODO]);
    db.create_choice("todo_tag", "work").unwrap();
    let tag = db.choices("todo_tag").unwrap().remove(0);
    let new = new_note(&db, "todo_task", None, "")
        .set("status", "open")
        .unwrap()
        .set("due_at", "2026-12-24T09:00:00Z")
        .unwrap()
        .set("tag", vec![tag.id().as_str()])
        .unwrap();
    let note = db.create_note(&new).unwrap();
    assert_eq!(
        value_of(&note, "status"),
        PropertyValue::Choice(Some(ChoiceId::new("open")))
    );
    assert_eq!(
        value_of(&note, "due_at"),
        PropertyValue::Scalar(Some(Scalar::Timestamp(FormattedText::Valid(
            Timestamp::new("2026-12-24T09:00:00Z").unwrap()
        ))))
    );
    assert_eq!(
        value_of(&note, "tag"),
        PropertyValue::Choices(vec![tag.id().clone()])
    );
}

#[test]
fn creates_a_note_with_every_kind_of_property_from_strings_only() {
    let (db, _) = open_with("all_strings", &[ALL_KINDS]);
    let new = new_note(&db, "task", Some("t"), "b")
        .set("due_at", "2026-12-24T09:00:00Z")
        .unwrap()
        .set("due_date", "2026-12-24")
        .unwrap()
        .set("memo", "m")
        .unwrap()
        .set("score", "2.5")
        .unwrap()
        .set("anything", "x")
        .unwrap()
        .set("state", "open")
        .unwrap()
        .set("parent", "p1")
        .unwrap()
        .set("tag", vec!["b", "a"])
        .unwrap()
        .set("related", vec!["p1"])
        .unwrap();
    let note = db.create_note(&new).unwrap();
    let number = Number::real(2.5).unwrap();
    assert_eq!(
        value_of(&note, "score"),
        PropertyValue::Scalar(Some(Scalar::Number(number)))
    );
    assert_eq!(
        value_of(&note, "due_date"),
        PropertyValue::Scalar(Some(Scalar::Date(FormattedText::Valid(
            Date::new("2026-12-24").unwrap()
        ))))
    );
    assert_eq!(
        value_of(&note, "anything"),
        PropertyValue::Scalar(Some(Scalar::Text("x".into())))
    );
    assert_eq!(value_of(&note, "tag"), choices(&["a", "b"]));
    assert_eq!(
        value_of(&note, "related"),
        PropertyValue::Relations(vec![NoteId::new("p1")])
    );
}

#[test]
fn a_value_read_from_a_note_can_be_set_back_as_it_is() {
    let (db, _) = open_with("round_trip", &[ALL_KINDS]);
    let source = new_note(&db, "task", Some("t"), "b")
        .set("due_at", "2026-12-24T09:00:00Z")
        .unwrap()
        .set("score", "2.5")
        .unwrap()
        .set("anything", scalar(Scalar::Blob(vec![1, 2])))
        .unwrap()
        .set("state", "open")
        .unwrap()
        .set("parent", "p1")
        .unwrap()
        .set("tag", vec!["a", "b"])
        .unwrap()
        .set("related", vec!["p1"])
        .unwrap();
    let source = db.create_note(&source).unwrap();
    let mut copy = new_note(&db, "task", Some("t"), "b");
    for property in source.properties() {
        copy = copy
            .set(property.name().as_str(), property.value().clone())
            .unwrap();
    }
    let copy = db.create_note(&copy).unwrap();
    assert_ne!(copy.id(), source.id());
    let values = |note: &Note| -> Vec<PropertyValue> {
        note.properties()
            .iter()
            .map(|p| p.value().clone())
            .collect()
    };
    assert_eq!(values(&copy), values(&source));
}

#[test]
fn created_at_equals_updated_at_in_the_convention_form() {
    let (db, path) = open_with("timestamps", &[TODO]);
    let note = db
        .create_note(&new_note(&db, "todo_task", None, ""))
        .unwrap();
    assert!(matches!(note.created_at(), FormattedText::Valid(_)));
    assert_eq!(note.created_at(), note.updated_at());
    let stored: String = query(&path, "SELECT created_at FROM todo_task");
    assert!(Timestamp::new(stored).is_ok());
    let is_utc_now: bool = query(
        &path,
        "SELECT abs(unixepoch('now') - unixepoch(created_at)) < 60 FROM todo_task",
    );
    assert!(is_utc_now);
}

#[test]
fn creates_a_diary_entry_with_a_date() {
    let (db, _) = open_with("diary", &[DIARY]);
    let date = Date::new("2026-12-24").unwrap();
    let new = new_note(&db, "diary_entry", None, "dear diary")
        .set(
            "entry_date",
            scalar(Scalar::Date(FormattedText::Valid(date.clone()))),
        )
        .unwrap()
        .set("mood", "good")
        .unwrap();
    let note = db.create_note(&new).unwrap();
    assert_eq!(
        value_of(&note, "entry_date"),
        PropertyValue::Scalar(Some(Scalar::Date(FormattedText::Valid(date))))
    );
    assert_eq!(
        value_of(&note, "mood"),
        PropertyValue::Scalar(Some(Scalar::Text("good".into())))
    );
    assert_eq!(note.title(), None);
}

#[test]
fn omitted_properties_use_the_default_and_cleared_ones_are_null() {
    let (db, path) = open_with("defaults", &[ALL_KINDS]);
    let omitted = db
        .create_note(&new_note(&db, "task", Some("t"), ""))
        .unwrap();
    assert_eq!(
        value_of(&omitted, "memo"),
        PropertyValue::Scalar(Some(Scalar::Text("default memo".into())))
    );
    let cleared = new_note(&db, "task", Some("t"), "").clear("memo").unwrap();
    let cleared = db.create_note(&cleared).unwrap();
    assert_eq!(value_of(&cleared, "memo"), PropertyValue::Scalar(None));
    let is_null: bool = query(
        &path,
        &format!(
            "SELECT memo IS NULL FROM task WHERE id = '{}'",
            cleared.id()
        ),
    );
    assert!(is_null);
}

#[test]
fn a_missing_title_is_null_even_when_the_column_has_a_default() {
    let (db, _) = open_with("title_default", &[ALL_KINDS]);
    let note = db.create_note(&new_note(&db, "task", None, "")).unwrap();
    assert_eq!(note.title(), None);
}

#[test]
fn single_references_and_relations_are_written() {
    let (db, _) = open_with("references", &[ALL_KINDS]);
    let new = new_note(&db, "task", None, "")
        .set("state", choice("open"))
        .unwrap()
        .set("parent", relation("p1"))
        .unwrap()
        .set("tag", ["b", "a"])
        .unwrap()
        .set("related", relations(&["p1"]))
        .unwrap();
    let note = db.create_note(&new).unwrap();
    assert_eq!(
        value_of(&note, "state"),
        PropertyValue::Choice(Some(ChoiceId::new("open")))
    );
    assert_eq!(
        value_of(&note, "parent"),
        PropertyValue::Relation(Some(NoteId::new("p1")))
    );
    assert_eq!(value_of(&note, "tag"), choices(&["a", "b"]));
    assert_eq!(
        value_of(&note, "related"),
        PropertyValue::Relations(vec![NoteId::new("p1")])
    );
}

#[test]
fn awkward_names_and_values_are_written_as_given() {
    let table = "we\"ird 'task-名'";
    let column = "col \"x\" 'y' - 日本語";
    let junction = "j \"x\" 'y'";
    let setup = format!(
        "CREATE TABLE \"tag-1\" (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
         CREATE TABLE \"{t}\" (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL, \"{c}\" TEXT);
         CREATE TABLE \"{j}\" (\"own er\" TEXT NOT NULL REFERENCES \"{t}\"(id),
            \"tag-1\" TEXT NOT NULL REFERENCES \"tag-1\"(id));
         INSERT INTO \"tag-1\" VALUES ('it''s', 'x');",
        t = table.replace('"', "\"\""),
        c = column.replace('"', "\"\""),
        j = junction.replace('"', "\"\""),
    );
    let (db, _) = open_with("awkward", &[&setup]);
    let new = new_note(&db, table, Some("タイトル \"'"), "本文 'quote' \"dq\"")
        .set(column, "値 ' \" -")
        .unwrap()
        .set("tag-1", choices(&["it's"]))
        .unwrap();
    let note = db.create_note(&new).unwrap();
    assert_eq!(note.title().map(Title::as_str), Some("タイトル \"'"));
    assert_eq!(
        value_of(&note, column),
        PropertyValue::Scalar(Some(Scalar::Text("値 ' \" -".into())))
    );
    assert_eq!(value_of(&note, "tag-1"), choices(&["it's"]));
}

#[test]
fn nul_characters_in_the_body_and_text_are_kept() {
    let (db, path) = open_with("nul", &[ALL_KINDS]);
    let new = new_note(&db, "task", None, "a\0b")
        .set("memo", "c\0d")
        .unwrap();
    let note = db.create_note(&new).unwrap();
    assert_eq!(note.body().as_str(), "a\0b");
    assert_eq!(
        value_of(&note, "memo"),
        PropertyValue::Scalar(Some(Scalar::Text("c\0d".into())))
    );
    let length: i64 = query(
        &path,
        &format!(
            "SELECT length(CAST(body AS BLOB)) FROM task WHERE id = '{}'",
            note.id()
        ),
    );
    assert_eq!(length, 3);
}

#[test]
fn numbers_keep_their_storage_class() {
    let (db, path) = open_with("numbers", &[ALL_KINDS]);
    let cases = [
        (Number::real(3.0).unwrap(), "real"),
        (Number::real(f64::INFINITY).unwrap(), "real"),
        (Number::integer(i64::MIN), "integer"),
    ];
    for (number, class) in cases {
        let new = new_note(&db, "task", None, "")
            .set("anything", scalar(Scalar::Number(number)))
            .unwrap();
        let note = db.create_note(&new).unwrap();
        let sql = format!(
            "SELECT typeof(anything) FROM task WHERE id = '{}'",
            note.id()
        );
        assert_eq!(query::<String>(&path, &sql), class);
        assert_eq!(
            value_of(&note, "anything"),
            PropertyValue::Scalar(Some(Scalar::Number(number)))
        );
    }
}

#[test]
fn a_blob_is_written_as_a_blob() {
    let (db, path) = open_with("blob", &[ALL_KINDS]);
    let new = new_note(&db, "task", None, "")
        .set("anything", scalar(Scalar::Blob(vec![0, 1, 255])))
        .unwrap();
    let note = db.create_note(&new).unwrap();
    let sql = format!("SELECT anything FROM task WHERE id = '{}'", note.id());
    assert_eq!(query::<Vec<u8>>(&path, &sql), [0, 1, 255]);
    assert_eq!(
        value_of(&note, "anything"),
        PropertyValue::Scalar(Some(Scalar::Blob(vec![0, 1, 255])))
    );
}

#[test]
fn invalid_inputs_are_rejected_when_set() {
    let (db, _) = open_with("invalid", &[ALL_KINDS]);
    let new = || new_note(&db, "task", None, "");
    let name = |n: &str| PropertyName::new(n);
    assert_eq!(
        new().set("nothing", "x").unwrap_err(),
        SetPropertyError::UnknownProperty(name("nothing"))
    );
    assert_eq!(
        new()
            .set("memo", scalar(Scalar::Number(Number::integer(1))))
            .unwrap_err(),
        SetPropertyError::MismatchedValue(name("memo"))
    );
    assert_eq!(
        new().set("score", "abc").unwrap_err(),
        SetPropertyError::InvalidText(name("score"))
    );
    assert_eq!(
        new().set("tag", vec!["a", "a"]).unwrap_err(),
        SetPropertyError::DuplicateValue(name("tag"))
    );
    assert!(new().clear("nothing").is_err());
}

#[test]
fn a_missing_choice_is_a_foreign_key_violation_and_leaves_no_note() {
    let (db, path) = open_with("missing_choice", &[ALL_KINDS]);
    let single = new_note(&db, "task", None, "")
        .set("state", "nope")
        .unwrap();
    let multiple = new_note(&db, "task", None, "")
        .set("tag", vec!["a", "nope"])
        .unwrap();
    for new in [single, multiple] {
        let Err(CreateNoteError::Sqlite(err)) = db.create_note(&new) else {
            panic!("expected a sqlite error");
        };
        assert_eq!(err.kind(), &SqliteErrorKind::ForeignKeyViolation);
    }
    assert_eq!(count(&path, "task"), 1);
    assert_eq!(count(&path, "task_tag"), 0);
}

#[test]
fn a_used_property_that_changed_after_the_input_was_made_is_a_schema_change() {
    let alterations = [
        ("dropped", "ALTER TABLE task DROP COLUMN memo;"),
        (
            "kind",
            "ALTER TABLE task DROP COLUMN state; ALTER TABLE task ADD COLUMN state TEXT;",
        ),
    ];
    for (name, sql) in alterations {
        let (db, path) = open_with(&format!("changed_{name}"), &[ALL_KINDS]);
        let property = if name == "dropped" { "memo" } else { "state" };
        let new = new_note(&db, "task", None, "")
            .set(property, "x")
            .unwrap()
            .set("tag", vec!["a"])
            .unwrap();
        apply(&path, sql);
        assert_eq!(
            db.create_note(&new),
            Err(CreateNoteError::SchemaChanged(vec![PropertyName::new(
                property
            )]))
        );
        assert_eq!(count(&path, "task"), 1);
        assert_eq!(count(&path, "task_tag"), 0);
    }
}

#[test]
fn every_changed_property_is_reported_on_create() {
    let (db, path) = open_with("changed_both", &[ALL_KINDS]);
    let new = new_note(&db, "task", None, "")
        .set("state", "x")
        .unwrap()
        .set("memo", "x")
        .unwrap();
    apply(
        &path,
        "ALTER TABLE task DROP COLUMN memo; ALTER TABLE task DROP COLUMN state;",
    );
    let err = db.create_note(&new).unwrap_err();
    assert_eq!(
        err,
        CreateNoteError::SchemaChanged(vec![PropertyName::new("memo"), PropertyName::new("state")])
    );
    assert_eq!(
        err.to_string(),
        "properties changed since the input was made: memo, state"
    );
    assert_eq!(count(&path, "task"), 1);
}

const CHANGE_UNUSED: &str = "
    ALTER TABLE task ADD COLUMN extra TEXT DEFAULT 'e';
    ALTER TABLE task DROP COLUMN score;
    DROP TABLE task_link;";

#[test]
fn unused_properties_added_or_dropped_after_the_input_was_made_do_not_matter() {
    let (db, path) = open_with("added", &[ALL_KINDS]);
    let new = new_note(&db, "task", None, "").set("memo", "x").unwrap();
    apply(&path, CHANGE_UNUSED);
    let note = db.create_note(&new).unwrap();
    assert_eq!(value_of(&note, "memo"), scalar(Scalar::Text("x".into())));
    assert_eq!(value_of(&note, "extra"), scalar(Scalar::Text("e".into())));
    assert_eq!(count(&path, "task"), 2);
}

#[test]
fn a_table_that_is_gone_after_the_input_was_made_is_not_a_note_table() {
    let setup = "CREATE TABLE loner (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
        created_at TEXT NOT NULL, updated_at TEXT NOT NULL);";
    let (db, path) = open_with("gone", &[setup, "CREATE TABLE keep (x)"]);
    let new = new_note(&db, "loner", None, "");
    apply(&path, "DROP TABLE loner;");
    assert_eq!(
        db.create_note(&new),
        Err(CreateNoteError::NotNoteTable(TableName::new("loner")))
    );
    assert_eq!(count(&path, "keep"), 0);
}

const REPLACING_SLUG: &str = "
    CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
        created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
        slug TEXT UNIQUE ON CONFLICT REPLACE);
    INSERT INTO task VALUES
        ('n1', NULL, 'B1', '2000-01-01T00:00:00Z', '2000-01-01T00:00:00Z', 's1'),
        ('n2', NULL, 'B2', '2000-01-01T00:00:00Z', '2000-01-01T00:00:00Z', 's2');";

#[test]
fn a_column_conflict_clause_does_not_replace_another_note_on_create() {
    let (db, path) = open_with("conflict_create", &[REPLACING_SLUG]);
    let new = new_note(&db, "task", None, "").set("slug", "s1").unwrap();
    let Err(CreateNoteError::Sqlite(err)) = db.create_note(&new) else {
        panic!("expected a sqlite error");
    };
    assert_eq!(err.kind(), &SqliteErrorKind::UniqueViolation);
    assert_eq!(task_ids(&path), "n1,n2");
}

#[test]
fn a_create_ignored_by_a_trigger_is_not_stored() {
    let trigger = "CREATE TRIGGER ignore_insert BEFORE INSERT ON task
        BEGIN SELECT RAISE(IGNORE); END;";
    let (db, path) = open_with("ignored_create", &[ALL_KINDS, trigger]);
    let new = new_note(&db, "task", None, "");
    assert_eq!(db.create_note(&new), Err(CreateNoteError::NotStored));
    assert_eq!(count(&path, "task"), 1);
}

const OLD: &str = "2000-01-01T00:00:00Z";

const UPDATE_SETUP: &str = "
    ALTER TABLE task_tag ADD COLUMN extra TEXT;
    UPDATE task SET updated_at = '2000-01-01T00:00:00Z';
    INSERT INTO task VALUES ('n1', 'T1', 'B1', '2000-01-01T00:00:00Z', '2000-01-01T00:00:00Z',
        NULL, NULL, 'm1', NULL, NULL, 'open', NULL);
    INSERT INTO task VALUES ('n2', 'T2', 'B2', '2000-01-01T00:00:00Z', '2000-01-01T00:00:00Z',
        NULL, NULL, 'm2', NULL, NULL, NULL, NULL);
    INSERT INTO task_tag VALUES ('n1', 'a', 'x'), ('n1', 'b', 'y'), ('n2', 'a', 'z');";

fn open_for_update(name: &str) -> (Database, std::path::PathBuf) {
    open_with(name, &[ALL_KINDS, UPDATE_SETUP])
}

fn patch(db: &Database, table: &str) -> NotePatch {
    let catalog = db.catalog().unwrap();
    NotePatch::new(catalog.find_note_schema(table).unwrap())
}

fn n(id: &str) -> NoteId {
    NoteId::new(id)
}

fn updated_at(path: &Path, id: &str) -> String {
    query(
        path,
        &format!("SELECT updated_at FROM task WHERE id = '{id}'"),
    )
}

fn dump(path: &Path) -> Vec<String> {
    let conn = Connection::open(path).unwrap();
    let mut stmt = conn
        .prepare(
            "SELECT 'task ' || quote(id) || quote(title) || quote(body) || quote(updated_at)
                 || quote(memo) || quote(state) FROM task
             UNION ALL SELECT 'tag ' || quote(task) || quote(tag) || quote(extra) FROM task_tag
             UNION ALL SELECT 'link ' || quote(task) || quote(related) FROM task_link
             ORDER BY 1",
        )
        .unwrap();
    stmt.query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn tag_rows(path: &Path, id: &str) -> Vec<(String, Option<String>)> {
    let conn = Connection::open(path).unwrap();
    let mut stmt = conn
        .prepare("SELECT tag, extra FROM task_tag WHERE task = ?1 ORDER BY tag")
        .unwrap();
    stmt.query_map([id], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn omitted_values_do_not_change() {
    let (db, path) = open_for_update("keeps");
    let note = db
        .update_note(&n("n1"), &patch(&db, "task").body("new body"))
        .unwrap();
    assert_eq!(note.body().as_str(), "new body");
    assert_eq!(note.title().map(Title::as_str), Some("T1"));
    assert_eq!(
        value_of(&note, "memo"),
        PropertyValue::Scalar(Some(Scalar::Text("m1".into())))
    );
    assert_eq!(
        value_of(&note, "state"),
        PropertyValue::Choice(Some(ChoiceId::new("open")))
    );
    assert_eq!(value_of(&note, "tag"), choices(&["a", "b"]));
    assert_ne!(updated_at(&path, "n1"), OLD);
    assert_eq!(updated_at(&path, "n2"), OLD);
}

#[test]
fn every_kind_of_property_can_be_updated_from_strings_only() {
    let (db, _) = open_for_update("strings");
    let patch = patch(&db, "task")
        .set("due_at", "2026-12-24T09:00:00Z")
        .unwrap()
        .set("due_date", "2026-12-24")
        .unwrap()
        .set("memo", "new")
        .unwrap()
        .set("score", "7")
        .unwrap()
        .set("state", "open")
        .unwrap()
        .set("parent", "n2")
        .unwrap()
        .set("tag", vec!["b"])
        .unwrap()
        .set("related", vec!["n2"])
        .unwrap();
    let note = db.update_note(&n("n1"), &patch).unwrap();
    assert_eq!(
        value_of(&note, "memo"),
        PropertyValue::Scalar(Some(Scalar::Text("new".into())))
    );
    assert_eq!(
        value_of(&note, "score"),
        PropertyValue::Scalar(Some(Scalar::Number(Number::real(7.0).unwrap())))
    );
    assert_eq!(
        value_of(&note, "parent"),
        PropertyValue::Relation(Some(n("n2")))
    );
    assert_eq!(value_of(&note, "tag"), choices(&["b"]));
    assert_eq!(
        value_of(&note, "related"),
        PropertyValue::Relations(vec![n("n2")])
    );
}

#[test]
fn update_a_value_read_from_a_note_can_be_set_back_as_it_is() {
    let (db, _) = open_for_update("round_trip_update");
    let source = db.note("task", &n("n1")).unwrap().unwrap();
    let mut patch = patch(&db, "task");
    for property in source.properties() {
        patch = patch
            .set(property.name().as_str(), property.value().clone())
            .unwrap();
    }
    let copy = db.update_note(&n("n2"), &patch).unwrap();
    let values = |note: &Note| -> Vec<PropertyValue> {
        note.properties()
            .iter()
            .map(|p| p.value().clone())
            .collect()
    };
    assert_eq!(values(&copy), values(&source));
}

#[test]
fn title_can_be_set_and_cleared() {
    let (db, _) = open_for_update("title");
    let note = db
        .update_note(&n("n1"), &patch(&db, "task").title("renamed"))
        .unwrap();
    assert_eq!(note.title().map(Title::as_str), Some("renamed"));
    let note = db
        .update_note(&n("n1"), &patch(&db, "task").clear_title())
        .unwrap();
    assert_eq!(note.title(), None);
}

#[test]
fn cleared_properties_become_null_or_empty() {
    let (db, path) = open_for_update("clear");
    let patch = patch(&db, "task")
        .clear("memo")
        .unwrap()
        .clear("state")
        .unwrap()
        .clear("tag")
        .unwrap();
    let note = db.update_note(&n("n1"), &patch).unwrap();
    assert_eq!(value_of(&note, "memo"), PropertyValue::Scalar(None));
    assert_eq!(value_of(&note, "state"), PropertyValue::Choice(None));
    assert_eq!(value_of(&note, "tag"), PropertyValue::Choices(vec![]));
    assert!(tag_rows(&path, "n1").is_empty());
    assert_eq!(tag_rows(&path, "n2").len(), 1);
}

#[test]
fn a_junction_update_keeps_the_extra_columns_of_remaining_rows() {
    let (db, path) = open_for_update("diff");
    let patch = patch(&db, "task").set("tag", vec!["b"]).unwrap();
    let note = db.update_note(&n("n1"), &patch).unwrap();
    assert_eq!(value_of(&note, "tag"), choices(&["b"]));
    assert_eq!(
        tag_rows(&path, "n1"),
        [("b".to_owned(), Some("y".to_owned()))]
    );
    assert_eq!(
        tag_rows(&path, "n2"),
        [("a".to_owned(), Some("z".to_owned()))]
    );
}

#[test]
fn updating_only_a_junction_advances_updated_at() {
    let (db, path) = open_for_update("junction_time");
    let patch = patch(&db, "task").set("tag", vec!["a"]).unwrap();
    let note = db.update_note(&n("n1"), &patch).unwrap();
    assert_ne!(updated_at(&path, "n1"), OLD);
    assert!(matches!(note.updated_at(), FormattedText::Valid(_)));
    assert_eq!(
        note.updated_at(),
        &FormattedText::Valid(Timestamp::new(updated_at(&path, "n1")).unwrap())
    );
}

#[test]
fn an_empty_patch_writes_nothing_and_returns_the_note() {
    let (db, path) = open_for_update("empty");
    let before = dump(&path);
    let note = db.update_note(&n("n1"), &patch(&db, "task")).unwrap();
    assert_eq!(dump(&path), before);
    assert_eq!(note.id(), &n("n1"));
    assert_eq!(updated_at(&path, "n1"), OLD);
}

#[test]
fn the_stored_spelling_of_the_id_is_used_for_the_junction() {
    let setup = "
        CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
        CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL COLLATE NOCASE, title TEXT,
            body TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
        CREATE TABLE task_tag (task TEXT NOT NULL REFERENCES task(id),
            tag TEXT NOT NULL REFERENCES tag(id));
        INSERT INTO tag VALUES ('a', 'A'), ('b', 'B');
        INSERT INTO task VALUES ('Abc', NULL, '', '2000-01-01T00:00:00Z', '2000-01-01T00:00:00Z');
        INSERT INTO task_tag VALUES ('Abc', 'a');";
    let (db, path) = open_with("nocase", &[setup]);
    let patch = patch(&db, "task").set("tag", vec!["a", "b"]).unwrap();
    let note = db.update_note(&n("abc"), &patch).unwrap();
    assert_eq!(note.id(), &n("Abc"));
    assert_eq!(value_of(&note, "tag"), choices(&["a", "b"]));
    assert_eq!(count(&path, "task_tag"), 2);
    let owners: i64 = query(&path, "SELECT count(*) FROM task_tag WHERE task = 'Abc'");
    assert_eq!(owners, 2);
}

#[test]
fn the_later_property_in_schema_order_wins_for_a_link_to_itself() {
    let (db, path) = open_for_update("self_link");
    let me = || vec!["n1"];

    let first = patch(&db, "task")
        .set("related", me())
        .unwrap()
        .clear("task")
        .unwrap();
    let note = db.update_note(&n("n1"), &first).unwrap();
    assert_eq!(value_of(&note, "related"), PropertyValue::Relations(vec![]));
    assert_eq!(value_of(&note, "task"), PropertyValue::Relations(vec![]));
    assert_eq!(count(&path, "task_link"), 0);

    let second = patch(&db, "task")
        .set("task", me())
        .unwrap()
        .clear("related")
        .unwrap();
    let note = db.update_note(&n("n1"), &second).unwrap();
    assert_eq!(
        value_of(&note, "task"),
        PropertyValue::Relations(vec![n("n1")])
    );
    assert_eq!(
        value_of(&note, "related"),
        PropertyValue::Relations(vec![n("n1")])
    );
    assert_eq!(count(&path, "task_link"), 1);
}

#[test]
fn invalid_inputs_are_rejected_when_set_and_nothing_changes() {
    let (db, path) = open_for_update("errors");
    let before = dump(&path);
    let name = |n: &str| PropertyName::new(n);
    let patch = || patch(&db, "task").body("x");
    assert_eq!(
        patch().set("nothing", "x").unwrap_err(),
        SetPropertyError::UnknownProperty(name("nothing"))
    );
    assert_eq!(
        patch()
            .set("memo", scalar(Scalar::Number(Number::integer(1))))
            .unwrap_err(),
        SetPropertyError::MismatchedValue(name("memo"))
    );
    assert_eq!(
        patch().set("due_at", "tomorrow").unwrap_err(),
        SetPropertyError::InvalidText(name("due_at"))
    );
    assert_eq!(
        patch().set("tag", vec!["a", "a"]).unwrap_err(),
        SetPropertyError::DuplicateValue(name("tag"))
    );
    assert!(patch().clear("nothing").is_err());
    assert_eq!(dump(&path), before);
}

#[test]
fn a_missing_note_is_reported_and_nothing_changes() {
    let (db, path) = open_for_update("not_found");
    let before = dump(&path);
    assert_eq!(
        db.update_note(&n("none"), &patch(&db, "task").body("x")),
        Err(UpdateNoteError::NoteNotFound(n("none")))
    );
    assert_eq!(
        db.update_note(&n("none"), &patch(&db, "task")),
        Err(UpdateNoteError::NoteNotFound(n("none")))
    );
    assert_eq!(dump(&path), before);
}

#[test]
fn a_missing_note_with_a_multiple_property_writes_no_junction_rows() {
    let (db, path) = open_for_update("not_found_junction");
    let before = count(&path, "task_tag");
    let patch = patch(&db, "task").set("tag", vec!["a", "b"]).unwrap();
    assert_eq!(
        db.update_note(&n("none"), &patch),
        Err(UpdateNoteError::NoteNotFound(n("none")))
    );
    assert_eq!(count(&path, "task_tag"), before);
}

#[test]
fn update_a_used_property_that_changed_after_the_input_was_made_is_a_schema_change() {
    let (db, path) = open_for_update("schema_changed");
    let patch = patch(&db, "task")
        .body("x")
        .set("tag", vec!["a"])
        .unwrap()
        .set("memo", "y")
        .unwrap();
    apply(&path, "ALTER TABLE task DROP COLUMN memo;");
    assert_eq!(
        db.update_note(&n("n1"), &patch),
        Err(UpdateNoteError::SchemaChanged(vec![PropertyName::new(
            "memo"
        )]))
    );
    let body: String = query(&path, "SELECT body FROM task WHERE id = 'n1'");
    assert_eq!(body, "B1");
    assert_eq!(tag_rows(&path, "n1").len(), 2);
    assert_eq!(updated_at(&path, "n1"), OLD);
}

#[test]
fn update_reports_every_changed_property() {
    let (db, path) = open_for_update("changed_both_update");
    let patch = patch(&db, "task")
        .set("state", "x")
        .unwrap()
        .set("memo", "y")
        .unwrap();
    apply(
        &path,
        "ALTER TABLE task DROP COLUMN memo; ALTER TABLE task DROP COLUMN state;",
    );
    assert_eq!(
        db.update_note(&n("n1"), &patch),
        Err(UpdateNoteError::SchemaChanged(vec![
            PropertyName::new("memo"),
            PropertyName::new("state")
        ]))
    );
}

#[test]
fn update_unused_properties_added_or_dropped_after_the_input_was_made_do_not_matter() {
    let (db, path) = open_for_update("added_update");
    let patch = patch(&db, "task").set("memo", "x").unwrap();
    apply(&path, CHANGE_UNUSED);
    let note = db.update_note(&n("n1"), &patch).unwrap();
    assert_eq!(value_of(&note, "memo"), scalar(Scalar::Text("x".into())));
    assert_eq!(value_of(&note, "extra"), scalar(Scalar::Text("e".into())));
}

#[test]
fn update_a_table_that_is_gone_after_the_input_was_made_is_not_a_note_table() {
    let setup = "CREATE TABLE loner (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
        created_at TEXT NOT NULL, updated_at TEXT NOT NULL);";
    let (db, path) = open_with("gone_update", &[ALL_KINDS, UPDATE_SETUP, setup]);
    let before = dump(&path);
    let patch = patch(&db, "loner").body("x");
    apply(&path, "DROP TABLE loner;");
    assert_eq!(
        db.update_note(&n("n1"), &patch),
        Err(UpdateNoteError::NotNoteTable(TableName::new("loner")))
    );
    assert_eq!(dump(&path), before);
}

#[test]
fn a_missing_choice_is_a_foreign_key_violation_and_rolls_everything_back() {
    let (db, path) = open_for_update("fk");
    let before = dump(&path);
    let patches = [
        patch(&db, "task")
            .body("x")
            .set("state", choice("nope"))
            .unwrap(),
        patch(&db, "task")
            .body("x")
            .set("tag", vec!["b", "nope"])
            .unwrap(),
    ];
    for patch in patches {
        let Err(UpdateNoteError::Sqlite(err)) = db.update_note(&n("n1"), &patch) else {
            panic!("expected a sqlite error");
        };
        assert_eq!(err.kind(), &SqliteErrorKind::ForeignKeyViolation);
        assert_eq!(dump(&path), before);
    }
}

#[test]
fn an_update_ignored_by_a_trigger_is_not_stored() {
    let trigger = "CREATE TRIGGER ignore_update BEFORE UPDATE ON task
        BEGIN SELECT RAISE(IGNORE); END;";
    let (db, path) = open_with("ignored", &[ALL_KINDS, UPDATE_SETUP, trigger]);
    let before = dump(&path);
    let patch = patch(&db, "task").body("x").set("tag", vec!["a"]).unwrap();
    assert_eq!(
        db.update_note(&n("n1"), &patch),
        Err(UpdateNoteError::NotStored)
    );
    assert_eq!(dump(&path), before);
}

#[test]
fn a_column_conflict_clause_does_not_replace_another_note_on_update() {
    let (db, path) = open_with("conflict_update", &[REPLACING_SLUG]);
    let patch = patch(&db, "task").set("slug", "s1").unwrap();
    let Err(UpdateNoteError::Sqlite(err)) = db.update_note(&n("n2"), &patch) else {
        panic!("expected a sqlite error");
    };
    assert_eq!(err.kind(), &SqliteErrorKind::UniqueViolation);
    assert_eq!(task_ids(&path), "n1,n2");
}

#[test]
fn a_column_conflict_clause_does_not_replace_the_junction_row_of_another_note() {
    let setup = "
        CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
        CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
        CREATE TABLE task_tag (task TEXT NOT NULL REFERENCES task(id),
            tag TEXT NOT NULL UNIQUE ON CONFLICT REPLACE REFERENCES tag(id));
        INSERT INTO tag VALUES ('a', 'A');
        INSERT INTO task VALUES
            ('n1', NULL, '', '2000-01-01T00:00:00Z', '2000-01-01T00:00:00Z'),
            ('n2', NULL, '', '2000-01-01T00:00:00Z', '2000-01-01T00:00:00Z');
        INSERT INTO task_tag VALUES ('n1', 'a');";
    let (db, path) = open_with("conflict_junction", &[setup]);
    let patch = patch(&db, "task").set("tag", ["a"]).unwrap();
    let Err(UpdateNoteError::Sqlite(err)) = db.update_note(&n("n2"), &patch) else {
        panic!("expected a sqlite error");
    };
    assert_eq!(err.kind(), &SqliteErrorKind::UniqueViolation);
    assert_eq!(query::<String>(&path, "SELECT task FROM task_tag"), "n1");
}

#[test]
fn ids_that_differ_only_in_case_are_distinct_in_a_nocase_junction_column() {
    let setup = "
        CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
        CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
        CREATE TABLE task_tag (task TEXT NOT NULL REFERENCES task(id),
            tag TEXT NOT NULL COLLATE NOCASE REFERENCES tag(id));
        INSERT INTO tag VALUES ('a', 'lower'), ('A', 'upper');
        INSERT INTO task VALUES ('n1', NULL, '', '2000-01-01T00:00:00Z', '2000-01-01T00:00:00Z');
        INSERT INTO task_tag VALUES ('n1', 'a');";
    let (db, _) = open_with("nocase_target", &[setup]);
    let both = patch(&db, "task").set("tag", ["a", "A"]).unwrap();
    let note = db.update_note(&n("n1"), &both).unwrap();
    assert_eq!(value_of(&note, "tag"), choices(&["A", "a"]));
    let upper = patch(&db, "task").set("tag", ["A"]).unwrap();
    let note = db.update_note(&n("n1"), &upper).unwrap();
    assert_eq!(value_of(&note, "tag"), choices(&["A"]));
}

#[test]
fn a_note_removed_by_a_trigger_after_the_update_is_not_stored() {
    let trigger = "CREATE TRIGGER remove_updated AFTER UPDATE ON task
        BEGIN DELETE FROM task WHERE id = NEW.id; END;";
    let (db, path) = open_with("removed_update", &[ALL_KINDS, UPDATE_SETUP, trigger]);
    let before = dump(&path);
    let patch = patch(&db, "task").body("x");
    assert_eq!(
        db.update_note(&n("p1"), &patch),
        Err(UpdateNoteError::NotStored)
    );
    assert_eq!(dump(&path), before);
}

#[test]
fn update_waits_for_a_write_of_another_connection() {
    let (db, path) = open_for_update("busy");
    let patch = patch(&db, "task").body("x");
    let (locked, wait_for_lock) = mpsc::channel();
    let writer = thread::spawn(move || {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch("BEGIN IMMEDIATE; UPDATE tag SET label = 'Z' WHERE id = 'a';")
            .unwrap();
        locked.send(()).unwrap();
        thread::sleep(Duration::from_millis(300));
        conn.execute_batch("COMMIT").unwrap();
    });
    wait_for_lock.recv().unwrap();
    let updated = db.update_note(&n("n1"), &patch);
    writer.join().unwrap();
    assert_eq!(updated.unwrap().body().as_str(), "x");
}

const DELETE_SCHEMA: &str = "
    CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
    CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
        created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
        parent TEXT REFERENCES task(id) ON DELETE SET NULL);
    CREATE TABLE task_tag (task TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE,
        tag TEXT NOT NULL REFERENCES tag(id));
    CREATE TABLE log (id TEXT PRIMARY KEY NOT NULL, task TEXT REFERENCES task(id));
    CREATE TABLE audit (id TEXT PRIMARY KEY NOT NULL,
        task TEXT REFERENCES task(id) ON DELETE RESTRICT);
    INSERT INTO tag VALUES ('a', 'A');
    INSERT INTO task VALUES
        ('n1', NULL, '', '2000-01-01T00:00:00Z', '2000-01-01T00:00:00Z', NULL),
        ('n2', NULL, '', '2000-01-01T00:00:00Z', '2000-01-01T00:00:00Z', NULL),
        ('child', NULL, '', '2000-01-01T00:00:00Z', '2000-01-01T00:00:00Z', 'n1');
    INSERT INTO task_tag VALUES ('n1', 'a'), ('n2', 'a');";

fn open_for_delete(name: &str, extra: &str) -> (Database, std::path::PathBuf) {
    open_with(name, &[DELETE_SCHEMA, extra])
}

#[test]
fn deleting_a_note_cascades_to_junction_rows_and_sets_null_on_references() {
    let (db, path) = open_for_delete("delete", "");
    db.delete_note("task", &n("n1")).unwrap();
    assert_eq!(task_ids(&path), "child,n2");
    assert_eq!(count(&path, "task_tag"), 1);
    let owner: String = query(&path, "SELECT task FROM task_tag");
    assert_eq!(owner, "n2");
    let parent_is_null: bool = query(&path, "SELECT parent IS NULL FROM task WHERE id = 'child'");
    assert!(parent_is_null);
    assert_eq!(updated_at(&path, "child"), OLD);
    assert_eq!(db.note("task", &n("n1")).unwrap(), None);
}

#[test]
fn deleting_from_something_that_is_not_a_note_table_or_a_missing_note_fails() {
    let (db, path) = open_for_delete("delete_errors", "");
    assert_eq!(
        db.delete_note("tag", &n("a")),
        Err(DeleteNoteError::NotNoteTable("tag".into()))
    );
    assert_eq!(
        db.delete_note("task", &n("none")),
        Err(DeleteNoteError::NoteNotFound(n("none")))
    );
    assert_eq!(task_ids(&path), "child,n1,n2");
    assert_eq!(count(&path, "task_tag"), 2);
}

#[test]
fn a_remaining_reference_without_on_delete_is_still_referenced_and_nothing_is_deleted() {
    let (db, path) = open_for_delete("still_referenced", "INSERT INTO log VALUES ('l1', 'n1');");
    assert_eq!(
        db.delete_note("task", &n("n1")),
        Err(DeleteNoteError::StillReferenced)
    );
    assert_eq!(task_ids(&path), "child,n1,n2");
    assert_eq!(count(&path, "task_tag"), 2);
    let parent: String = query(&path, "SELECT parent FROM task WHERE id = 'child'");
    assert_eq!(parent, "n1");
}

#[test]
fn a_remaining_restrict_reference_is_a_sqlite_error_and_nothing_is_deleted() {
    let (db, path) = open_for_delete("restrict", "INSERT INTO audit VALUES ('a1', 'n1');");
    assert!(matches!(
        db.delete_note("task", &n("n1")),
        Err(DeleteNoteError::Sqlite(_))
    ));
    assert_eq!(task_ids(&path), "child,n1,n2");
    assert_eq!(count(&path, "task_tag"), 2);
    let parent: String = query(&path, "SELECT parent FROM task WHERE id = 'child'");
    assert_eq!(parent, "n1");
}
