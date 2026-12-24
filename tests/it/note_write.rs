use rusqlite::Connection;
use std::path::Path;

use notesql::catalog::{PropertyName, TableName};
use notesql::choice::ChoiceId;
use notesql::note::{NewNote, Note, NoteId, PropertyValue, Scalar, SetPropertyError, Title};
use notesql::scalar::{Date, FormattedText, Number, Timestamp};
use notesql::{CreateNoteError, Database, SqliteErrorKind};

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
