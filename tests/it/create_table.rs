use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use notesql::note::{NewNote, NotePatch, PropertyValue};
use notesql::scalar::{FormattedText, Timestamp};
use notesql::schema::{
    Cardinality, NewProperty, NoteSchema, PropertyKind, PropertyName, TableName,
};
use notesql::{
    AddPropertyError, CreateChoiceTableError, CreateNoteTableError, Database, SqliteError,
};

use super::support::{self, choices, relations, value_of};

const TODO: &str = include_str!("fixtures/todo.sql");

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

fn describe(kind: &PropertyKind) -> String {
    let cardinality = |cardinality: &Cardinality| match cardinality {
        Cardinality::Single => "Single".to_owned(),
        Cardinality::Multiple { junction_table } => format!("Multiple({junction_table})"),
        _ => unreachable!(),
    };
    match kind {
        PropertyKind::Scalar(scalar) => format!("{scalar:?}"),
        PropertyKind::Choice {
            table,
            cardinality: c,
        } => format!("choice {table} {}", cardinality(c)),
        PropertyKind::Relation {
            table,
            cardinality: c,
        } => {
            format!("relation {table} {}", cardinality(c))
        }
        _ => unreachable!(),
    }
}

fn properties(schema: &NoteSchema) -> Vec<String> {
    schema
        .properties()
        .iter()
        .map(|p| format!("{}: {}", p.name(), describe(p.kind())))
        .collect()
}

fn text(name: &str) -> NewProperty {
    NewProperty::text(name).unwrap()
}

fn relations_of(property: &str, target_table: &str) -> NewProperty {
    NewProperty::relations(property, target_table).unwrap()
}

fn schema_of(db: &Database, table: &str) -> NoteSchema {
    db.catalog()
        .unwrap()
        .find_note_schema(table)
        .unwrap()
        .clone()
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

fn property_name(name: &str) -> PropertyName {
    PropertyName::new(name)
}

#[test]
fn every_kind_of_property_can_be_added_to_an_empty_file_and_written() {
    let (db, _) = empty("all_kinds");
    assert_eq!(
        db.create_choice_table("status").unwrap(),
        table_name("status")
    );
    db.create_choice_table("tag").unwrap();
    let task = db.create_note_table("task").unwrap();
    assert_eq!(task.table(), &table_name("task"));
    assert_eq!(properties(&task), Vec::<String>::new());
    db.create_note_table("project").unwrap();

    let steps = [
        (text("memo"), "memo: Text"),
        (NewProperty::number("score").unwrap(), "score: Number"),
        (
            NewProperty::timestamp("due_at").unwrap(),
            "due_at: Timestamp",
        ),
        (NewProperty::date("due_date").unwrap(), "due_date: Date"),
        (
            NewProperty::choice("state", "status").unwrap(),
            "state: choice status Single",
        ),
        (
            NewProperty::relation("parent", "task").unwrap(),
            "parent: relation task Single",
        ),
        (
            relations_of("project", "project"),
            "project: relation project Multiple(task_project)",
        ),
        (
            NewProperty::choices("tag", "tag").unwrap(),
            "tag: choice tag Multiple(task_tag)",
        ),
    ];
    let mut expected = Vec::new();
    for (property, summary) in steps {
        expected.push(summary.to_owned());
        let schema = db.add_property("task", property).unwrap();
        assert_eq!(properties(&schema), expected);
    }
    assert_eq!(properties(&schema_of(&db, "project")), Vec::<String>::new());

    let open = db.create_choice("status", "Open").unwrap();
    let work = db.create_choice("tag", "work").unwrap();
    let project = db
        .create_note(&NewNote::new(&schema_of(&db, "project"), Some("p"), "pb"))
        .unwrap();
    let parent = db
        .create_note(&NewNote::new(&schema_of(&db, "task"), None, "parent"))
        .unwrap();
    let new = NewNote::new(&schema_of(&db, "task"), Some("t"), "body")
        .set("memo", "m")
        .unwrap()
        .set("score", "1.5")
        .unwrap()
        .set("due_at", "2026-12-24T09:00:00Z")
        .unwrap()
        .set("due_date", "2026-12-24")
        .unwrap()
        .set("state", open.id().as_str())
        .unwrap()
        .set("tag", vec![work.id().as_str()])
        .unwrap()
        .set("parent", parent.id().as_str())
        .unwrap()
        .set("project", vec![project.id().as_str()])
        .unwrap();
    let task = db.create_note(&new).unwrap();
    assert_eq!(db.note("task", task.id()).unwrap(), Some(task.clone()));
    assert_eq!(value_of(&task, "tag"), choices(&[work.id().as_str()]));
    assert_eq!(
        value_of(&task, "project"),
        relations(&[project.id().as_str()])
    );
    let project = db.note("project", project.id()).unwrap().unwrap();
    assert!(project.properties().is_empty());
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
fn added_columns_are_nullable_without_defaults_and_references_set_null_on_delete() {
    let (db, path) = empty("single_columns");
    db.create_choice_table("status").unwrap();
    db.create_note_table("task").unwrap();
    for property in [
        text("memo"),
        NewProperty::number("score").unwrap(),
        NewProperty::timestamp("due_at").unwrap(),
        NewProperty::date("due_date").unwrap(),
        NewProperty::choice("state", "status").unwrap(),
        NewProperty::relation("parent", "task").unwrap(),
    ] {
        db.add_property("task", property).unwrap();
    }
    let not_nullable_or_defaulted: i64 = query(
        &path,
        "SELECT count(*) FROM pragma_table_info('task') \
         WHERE name IN ('memo', 'score', 'due_at', 'due_date', 'state', 'parent') \
         AND (\"notnull\" = 1 OR dflt_value IS NOT NULL)",
    );
    assert_eq!(not_nullable_or_defaulted, 0);
    let declared: String = query(
        &path,
        "SELECT group_concat(name || ' ' || type, ', ') FROM \
         (SELECT name, type FROM pragma_table_info('task') WHERE cid >= 5 ORDER BY cid)",
    );
    assert_eq!(
        declared,
        "memo TEXT, score NUMERIC, due_at TEXT, due_date TEXT, state TEXT, parent TEXT"
    );

    let open = db.create_choice("status", "Open").unwrap();
    insert_note(&path, "task", "p");
    exec(
        &path,
        &format!(
            "INSERT INTO task (id, body, created_at, updated_at, state, parent) \
             VALUES ('c', '', 'x', 'x', '{}', 'p')",
            open.id()
        ),
    )
    .unwrap();
    db.delete_choice("status", open.id()).unwrap();
    let state_is_null: bool = query(&path, "SELECT state IS NULL FROM task WHERE id = 'c'");
    assert!(state_is_null);
    db.delete_note("task", &notesql::note::NoteId::new("p"))
        .unwrap();
    let parent_is_null: bool = query(&path, "SELECT parent IS NULL FROM task WHERE id = 'c'");
    assert!(parent_is_null);
}

#[test]
fn junction_tables_cascade_on_both_sides_and_have_a_composite_primary_key() {
    let (db, path) = empty("junction_shape");
    db.create_choice_table("tag").unwrap();
    db.create_note_table("task").unwrap();
    db.create_note_table("project").unwrap();
    db.add_property("task", NewProperty::choices("tag", "tag").unwrap())
        .unwrap();
    db.add_property("task", relations_of("project", "project"))
        .unwrap();
    let tag = db.create_choice("tag", "t").unwrap();
    insert_note(&path, "task", "t1");
    insert_note(&path, "project", "p1");
    insert_note(&path, "project", "p2");
    exec(
        &path,
        &format!("INSERT INTO task_tag VALUES ('t1', '{}')", tag.id()),
    )
    .unwrap();
    exec(
        &path,
        "INSERT INTO task_project VALUES ('t1', 'p1'), ('t1', 'p2')",
    )
    .unwrap();

    assert!(
        exec(
            &path,
            &format!("INSERT INTO task_tag VALUES ('t1', '{}')", tag.id())
        )
        .is_err()
    );
    assert!(exec(&path, "INSERT INTO task_project VALUES ('t1', 'p1')").is_err());
    assert!(exec(&path, "INSERT INTO task_project VALUES (NULL, 'p1')").is_err());
    assert!(exec(&path, "INSERT INTO task_project VALUES ('t1', NULL)").is_err());
    let columns: String = query(
        &path,
        "SELECT group_concat(name, ',') FROM (SELECT name FROM pragma_table_info('task_project') ORDER BY cid)",
    );
    assert_eq!(columns, "owner,project");

    db.delete_note("project", &notesql::note::NoteId::new("p1"))
        .unwrap();
    let remaining: String = query(&path, "SELECT group_concat(project) FROM task_project");
    assert_eq!(remaining, "p2");
    db.delete_choice("tag", tag.id()).unwrap();
    let tag_rows: i64 = query(&path, "SELECT count(*) FROM task_tag");
    assert_eq!(tag_rows, 0);
    db.delete_note("task", &notesql::note::NoteId::new("t1"))
        .unwrap();
    let link_rows: i64 = query(&path, "SELECT count(*) FROM task_project");
    assert_eq!(link_rows, 0);
}

#[test]
fn adding_properties_keeps_existing_notes_and_leaves_the_new_property_empty() {
    let (db, path) = open_with("existing_notes", &[TODO]);
    exec(
        &path,
        "INSERT INTO todo_task (id, title, body, created_at, updated_at, status, due_at)
         VALUES ('n1', 'T', 'B', '2000-01-01T00:00:00Z', '2000-02-02T00:00:00Z', 'open', '2026-01-01T00:00:00Z')",
    )
    .unwrap();
    let dump = |path: &Path| -> String {
        query(
            path,
            "SELECT group_concat(id || '|' || ifnull(title, '-') || '|' || body || '|' || created_at \
             || '|' || updated_at || '|' || ifnull(status, '-') || '|' || ifnull(due_at, '-') \
             || '|' || ifnull(completed_at, '-'), ';') FROM todo_task",
        )
    };
    let before = dump(&path);

    db.add_property("todo_task", text("memo")).unwrap();
    db.add_property(
        "todo_task",
        NewProperty::choice("mood", "todo_status").unwrap(),
    )
    .unwrap();
    db.add_property(
        "todo_task",
        NewProperty::choices("label", "todo_tag").unwrap(),
    )
    .unwrap();
    db.add_property("todo_task", relations_of("next", "todo_task"))
        .unwrap();

    assert_eq!(dump(&path), before);
    let note = db
        .note("todo_task", &notesql::note::NoteId::new("n1"))
        .unwrap()
        .unwrap();
    assert_eq!(
        note.updated_at(),
        &FormattedText::Valid(Timestamp::new("2000-02-02T00:00:00Z").unwrap())
    );
    assert_eq!(value_of(&note, "memo"), PropertyValue::Scalar(None));
    assert_eq!(value_of(&note, "mood"), PropertyValue::Choice(None));
    assert_eq!(value_of(&note, "label"), PropertyValue::Choices(Vec::new()));
    assert_eq!(
        value_of(&note, "next"),
        PropertyValue::Relations(Vec::new())
    );
    assert_eq!(
        value_of(&note, "status"),
        PropertyValue::Choice(Some(notesql::choice::ChoiceId::new("open")))
    );
}

#[test]
fn relations_between_the_same_table_give_one_property_to_every_note() {
    let (db, path) = empty("self_relations");
    db.create_note_table("todo_task").unwrap();
    let schema = db
        .add_property("todo_task", relations_of("blocker", "todo_task"))
        .unwrap();
    assert_eq!(
        properties(&schema),
        ["blocker: relation todo_task Multiple(todo_task_blocker)"]
    );
    insert_note(&path, "todo_task", "a");
    insert_note(&path, "todo_task", "b");
    let a = db
        .note("todo_task", &notesql::note::NoteId::new("a"))
        .unwrap()
        .unwrap();
    let patch = NotePatch::new(&schema).set("blocker", vec!["b"]).unwrap();
    db.update_note(a.id(), &patch).unwrap();
    let b = db
        .note("todo_task", &notesql::note::NoteId::new("b"))
        .unwrap()
        .unwrap();
    assert_eq!(value_of(&b, "blocker"), relations(&[]));
    let a = db.note("todo_task", a.id()).unwrap().unwrap();
    assert_eq!(value_of(&a, "blocker"), relations(&["b"]));
    let columns: String = query(
        &path,
        "SELECT group_concat(name, ',') FROM (SELECT name FROM pragma_table_info('todo_task_blocker') ORDER BY cid)",
    );
    assert_eq!(columns, "owner,blocker");
}

#[test]
fn relations_do_not_give_the_target_table_a_property() {
    let (db, _) = empty("no_target_property");
    db.create_note_table("todo_task").unwrap();
    db.create_note_table("todo_project").unwrap();
    let schema = db
        .add_property("todo_task", relations_of("project", "todo_project"))
        .unwrap();
    assert_eq!(schema.table(), &table_name("todo_task"));
    assert_eq!(
        properties(&schema_of(&db, "todo_project")),
        Vec::<String>::new()
    );
}

#[test]
fn relations_in_both_directions_between_two_tables_do_not_affect_each_other() {
    let (db, path) = empty("both_directions");
    db.create_note_table("task").unwrap();
    db.create_note_table("project").unwrap();
    db.add_property("task", relations_of("project", "project"))
        .unwrap();
    db.add_property("project", relations_of("task", "task"))
        .unwrap();
    insert_note(&path, "task", "t1");
    insert_note(&path, "task", "t2");
    insert_note(&path, "project", "p1");
    insert_note(&path, "project", "p2");

    let task_schema = schema_of(&db, "task");
    let project_schema = schema_of(&db, "project");
    assert_eq!(
        properties(&task_schema),
        ["project: relation project Multiple(task_project)"]
    );
    assert_eq!(
        properties(&project_schema),
        ["task: relation task Multiple(project_task)"]
    );
    let t1 = notesql::note::NoteId::new("t1");
    let p2 = notesql::note::NoteId::new("p2");
    db.update_note(
        &t1,
        &NotePatch::new(&task_schema)
            .set("project", vec!["p1"])
            .unwrap(),
    )
    .unwrap();
    db.update_note(
        &p2,
        &NotePatch::new(&project_schema)
            .set("task", vec!["t2"])
            .unwrap(),
    )
    .unwrap();

    let read = |table: &str, id: &str, property: &str| {
        let note = db
            .note(table, &notesql::note::NoteId::new(id))
            .unwrap()
            .unwrap();
        value_of(&note, property)
    };
    assert_eq!(read("task", "t1", "project"), relations(&["p1"]));
    assert_eq!(read("task", "t2", "project"), relations(&[]));
    assert_eq!(read("project", "p1", "task"), relations(&[]));
    assert_eq!(read("project", "p2", "task"), relations(&["t2"]));
    let rows = |sql: &str| -> String { query(&path, sql) };
    assert_eq!(
        rows("SELECT group_concat(owner || '>' || project) FROM task_project"),
        "t1>p1"
    );
    assert_eq!(
        rows("SELECT group_concat(owner || '>' || task) FROM project_task"),
        "p2>t2"
    );
}

#[test]
fn two_relations_to_the_same_table_can_be_added_under_different_names() {
    let (db, _) = empty("two_relations");
    db.create_note_table("task").unwrap();
    db.create_note_table("project").unwrap();
    db.add_property("task", relations_of("main", "project"))
        .unwrap();
    let schema = db
        .add_property("task", relations_of("sub", "project"))
        .unwrap();
    assert_eq!(
        properties(&schema),
        [
            "main: relation project Multiple(task_main)",
            "sub: relation project Multiple(task_sub)"
        ]
    );
    assert_eq!(properties(&schema_of(&db, "project")), Vec::<String>::new());
}

#[test]
fn a_text_and_a_single_choice_can_be_named_owner() {
    let (db, _) = empty("owner_property");
    db.create_choice_table("tag").unwrap();
    let tag = db.create_choice("tag", "t").unwrap();
    db.create_note_table("task").unwrap();
    db.create_note_table("memo").unwrap();
    let task = db.add_property("task", text("owner")).unwrap();
    let memo = db
        .add_property("memo", NewProperty::choice("owner", "tag").unwrap())
        .unwrap();
    let stored_owner = |schema: &NoteSchema, value: &str| {
        let new = NewNote::new(schema, None, "b").set("owner", value).unwrap();
        let created = db.create_note(&new).unwrap();
        let stored = db.note(schema.table().as_str(), created.id()).unwrap();
        value_of(&stored.unwrap(), "owner")
    };
    assert_eq!(
        stored_owner(&task, "me"),
        PropertyValue::Scalar(Some(notesql::note::Scalar::Text("me".into())))
    );
    assert_eq!(
        stored_owner(&memo, tag.id().as_str()),
        PropertyValue::Choice(Some(tag.id().clone()))
    );
}

#[test]
fn a_single_relation_named_owner_coexists_with_a_multiple_relation() {
    let (db, path) = empty("owner_relation");
    db.create_note_table("task").unwrap();
    db.create_note_table("project").unwrap();
    db.add_property("task", NewProperty::relation("owner", "project").unwrap())
        .unwrap();
    let schema = db
        .add_property("task", relations_of("project", "project"))
        .unwrap();
    insert_note(&path, "project", "p1");
    let created = db
        .create_note(
            &NewNote::new(&schema, None, "b")
                .set("owner", "p1")
                .unwrap()
                .set("project", vec!["p1"])
                .unwrap(),
        )
        .unwrap();
    let stored = db.note("task", created.id()).unwrap().unwrap();
    assert_eq!(
        value_of(&stored, "owner"),
        PropertyValue::Relation(Some(notesql::note::NoteId::new("p1")))
    );
    assert_eq!(value_of(&stored, "project"), relations(&["p1"]));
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

fn todo_like(name: &str) -> (Database, PathBuf) {
    open_with(
        name,
        &[
            "CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
             CREATE TABLE project (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
                task TEXT REFERENCES project(id) ON DELETE SET NULL);
             CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL, memo TEXT,
                parent TEXT REFERENCES task(id) ON DELETE SET NULL);
             CREATE TABLE task_label (owner TEXT NOT NULL REFERENCES task(id),
                label TEXT NOT NULL REFERENCES tag(id));
             CREATE TABLE plain (x);",
        ],
    )
}

#[test]
fn add_property_errors_leave_the_file_unchanged() {
    let (db, path) = todo_like("add_errors");
    let before = master(&path);
    let choices_of = |name: &str, table: &str| NewProperty::choices(name, table).unwrap();
    let cases: Vec<(&str, NewProperty, AddPropertyError)> = vec![
        (
            "tag",
            text("x"),
            AddPropertyError::NotNoteTable("tag".into()),
        ),
        (
            "missing",
            text("x"),
            AddPropertyError::NotNoteTable("missing".into()),
        ),
        (
            "plain",
            text("x"),
            AddPropertyError::NotNoteTable("plain".into()),
        ),
        (
            "task",
            NewProperty::choice("x", "project").unwrap(),
            AddPropertyError::NotChoiceTable(table_name("project")),
        ),
        (
            "task",
            choices_of("x", "missing"),
            AddPropertyError::NotChoiceTable(table_name("missing")),
        ),
        (
            "task",
            NewProperty::relation("x", "tag").unwrap(),
            AddPropertyError::NotTargetNoteTable(table_name("tag")),
        ),
        (
            "task",
            relations_of("x", "missing"),
            AddPropertyError::NotTargetNoteTable(table_name("missing")),
        ),
        (
            "task",
            text("MEMO"),
            AddPropertyError::PropertyExists {
                table: table_name("task"),
                property: property_name("MEMO"),
            },
        ),
        (
            "task",
            NewProperty::choice("parent", "tag").unwrap(),
            AddPropertyError::PropertyExists {
                table: table_name("task"),
                property: property_name("parent"),
            },
        ),
        (
            "task",
            choices_of("Label", "tag"),
            AddPropertyError::PropertyExists {
                table: table_name("task"),
                property: property_name("Label"),
            },
        ),
        (
            "task",
            relations_of("memo", "project"),
            AddPropertyError::PropertyExists {
                table: table_name("task"),
                property: property_name("memo"),
            },
        ),
        (
            "task",
            choices_of("kind", "tag"),
            AddPropertyError::JunctionTableExists(table_name("task_kind")),
        ),
    ];
    exec(&path, "CREATE TABLE task_kind (x)").unwrap();
    let before_kind = master(&path);
    assert_ne!(before, before_kind);
    for (table, property, expected) in cases {
        assert_eq!(
            db.add_property(table, property.clone()),
            Err(expected),
            "{table} {property:?}"
        );
        assert_eq!(master(&path), before_kind);
    }
}

#[test]
fn junction_table_name_collisions_ignore_ascii_case() {
    let (db, path) = todo_like("junction_case");
    exec(&path, "CREATE VIEW TASK_KIND AS SELECT 1").unwrap();
    let before = master(&path);
    assert_eq!(
        db.add_property("task", NewProperty::choices("kind", "tag").unwrap()),
        Err(AddPropertyError::JunctionTableExists(table_name(
            "task_kind"
        )))
    );
    assert_eq!(
        db.add_property("task", relations_of("kind", "project")),
        Err(AddPropertyError::JunctionTableExists(table_name(
            "task_kind"
        )))
    );
    assert_eq!(master(&path), before);
}

#[test]
fn a_property_that_cannot_be_read_back_is_not_stored_and_rolls_back_the_write() {
    let (db, path) = open_with(
        "not_stored",
        &[
            "CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
             CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
             CREATE TABLE task_a (owner TEXT NOT NULL REFERENCES task(id), x TEXT NOT NULL REFERENCES tag(id));
             CREATE TABLE task_b (owner TEXT NOT NULL REFERENCES task(id), x TEXT NOT NULL REFERENCES tag(id));",
        ],
    );
    assert!(schema_of(&db, "task").properties().is_empty());
    let before = master(&path);
    assert_eq!(
        db.add_property("task", text("x")),
        Err(AddPropertyError::NotStored)
    );
    assert_eq!(
        db.add_property("task", relations_of("x", "task")),
        Err(AddPropertyError::NotStored)
    );
    assert_eq!(master(&path), before);
}

#[test]
fn sqlite_rejections_are_returned_as_sqlite_errors_without_changing_the_file() {
    let (db, path) = open_with(
        "sqlite_errors",
        &[
            "CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
             CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
             CREATE TABLE sqlite (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
             CREATE TABLE strict_task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL) STRICT;",
        ],
    );
    let before = master(&path);
    let sqlite = |result: Result<NoteSchema, AddPropertyError>| -> SqliteError {
        match result {
            Err(AddPropertyError::Sqlite(err)) => err,
            other => panic!("expected a Sqlite error: {other:?}"),
        }
    };
    sqlite(db.add_property("strict_task", NewProperty::number("n").unwrap()));
    sqlite(db.add_property("sqlite", NewProperty::choices("x", "tag").unwrap()));
    assert_eq!(master(&path), before);
}

#[test]
fn quotes_spaces_and_japanese_in_names_are_kept() {
    let (db, _) = empty("weird_names");
    let note = "my \"note\" ノート";
    let tag = "選択 \"肢\"";
    db.create_note_table(note).unwrap();
    db.create_choice_table(tag).unwrap();
    db.add_property(note, text("メモ \"x\"")).unwrap();
    db.add_property(note, NewProperty::choice("状態 'a'", tag).unwrap())
        .unwrap();
    let schema = db
        .add_property(note, NewProperty::choices("タグ one", tag).unwrap())
        .unwrap();
    assert_eq!(
        properties(&schema),
        [
            "メモ \"x\": Text".to_owned(),
            format!("状態 'a': choice {tag} Single"),
            format!("タグ one: choice {tag} Multiple({note}_タグ one)"),
        ]
    );
    let choice = db.create_choice(tag, "ラベル").unwrap();
    let new = NewNote::new(&schema, None, "本文")
        .set("メモ \"x\"", "m")
        .unwrap()
        .set("状態 'a'", choice.id().as_str())
        .unwrap()
        .set("タグ one", vec![choice.id().as_str()])
        .unwrap();
    let created = db.create_note(&new).unwrap();
    assert_eq!(db.note(note, created.id()).unwrap(), Some(created));
}

#[test]
fn names_that_differ_only_in_ascii_case_are_duplicates() {
    let (db, _) = empty("case_duplicates");
    db.create_note_table("Task").unwrap();
    assert_eq!(
        db.create_note_table("task"),
        Err(CreateNoteTableError::NameExists(table_name("task")))
    );
    db.add_property("task", text("Memo")).unwrap();
    assert!(matches!(
        db.add_property("TASK", text("memo")),
        Err(AddPropertyError::PropertyExists { .. })
    ));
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

#[test]
fn add_property_waits_for_a_write_of_another_connection() {
    let (db, path) = open_with("busy_property", &["CREATE TABLE lock_t (x)"]);
    db.create_note_table("task").unwrap();
    db.create_choice_table("tag").unwrap();
    let added =
        with_other_connection_writing(path.clone(), || db.add_property("task", text("memo")));
    added.unwrap();
    let added = with_other_connection_writing(path, || {
        db.add_property("task", NewProperty::choices("tag", "tag").unwrap())
    });
    added.unwrap();
}

#[test]
fn notes_made_for_the_old_schema_can_still_be_written_after_a_property_is_added() {
    let (db, path) = open_with("old_schema", &[TODO]);
    insert_note(&path, "todo_task", "n1");
    let old = schema_of(&db, "todo_task");
    let new = NewNote::new(&old, Some("t"), "b")
        .set("status", "open")
        .unwrap();
    let patch = NotePatch::new(&old)
        .body("changed")
        .set("status", "done")
        .unwrap();

    db.add_property("todo_task", text("memo")).unwrap();
    db.add_property(
        "todo_task",
        NewProperty::choices("label", "todo_tag").unwrap(),
    )
    .unwrap();

    let created = db.create_note(&new).unwrap();
    assert_eq!(value_of(&created, "memo"), PropertyValue::Scalar(None));
    assert_eq!(
        value_of(&created, "label"),
        PropertyValue::Choices(Vec::new())
    );
    let updated = db
        .update_note(&notesql::note::NoteId::new("n1"), &patch)
        .unwrap();
    assert_eq!(updated.body().as_str(), "changed");
    assert_eq!(value_of(&updated, "memo"), PropertyValue::Scalar(None));
}

#[test]
fn target_tables_may_be_spelled_with_different_ascii_case() {
    let (db, path) = empty("target_case");
    db.create_choice_table("Status").unwrap();
    db.create_note_table("Task").unwrap();
    db.create_note_table("Project").unwrap();
    db.add_property("task", NewProperty::choice("state", "STATUS").unwrap())
        .unwrap();
    db.add_property("task", NewProperty::choices("tag", "status").unwrap())
        .unwrap();
    db.add_property("task", NewProperty::relation("parent", "TASK").unwrap())
        .unwrap();
    let schema = db
        .add_property("task", relations_of("project", "PROJECT"))
        .unwrap();
    assert_eq!(schema.properties().len(), 4);
    assert_eq!(schema_of(&db, "project").properties().len(), 0);
    let definitions: String = query(&path, "SELECT group_concat(sql) FROM sqlite_master");
    for stored in ["Status", "Task", "Project"] {
        assert!(definitions.contains(&format!("REFERENCES \"{stored}\"")));
    }
    for given in ["STATUS", "status", "TASK", "task", "PROJECT"] {
        assert!(!definitions.contains(&format!("REFERENCES \"{given}\"")));
    }
}
