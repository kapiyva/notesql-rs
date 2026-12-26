use rusqlite::Connection;
use rusqlite::config::DbConfig;
use std::path::PathBuf;

use notesql::Database;
use notesql::schema::{Cardinality, PropertyKind, ScalarType, TableName};

use super::support;

const BASIC: &str = include_str!("fixtures/basic.sql");
const TODO: &str = include_str!("fixtures/todo.sql");
const DIARY: &str = include_str!("fixtures/diary.sql");

fn db_path(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("catalog_{name}.db"));
    let _ = std::fs::remove_file(&path);
    path
}

fn apply(path: &PathBuf, sqls: &[&str]) {
    let conn = Connection::open(path).unwrap();
    for sql in sqls {
        conn.execute_batch(sql).unwrap();
    }
}

fn names(db: &Database) -> (Vec<String>, Vec<String>) {
    let catalog = db.catalog().unwrap();
    (
        catalog
            .note_schemas()
            .iter()
            .map(|s| s.table().to_string())
            .collect(),
        catalog
            .choice_tables()
            .iter()
            .map(|t| t.to_string())
            .collect(),
    )
}

fn strs(values: &[&str]) -> Vec<String> {
    values.iter().map(|s| s.to_string()).collect()
}

#[test]
fn basic_format() {
    let path = db_path("basic");
    apply(&path, &[BASIC]);
    let db = Database::open(&path).unwrap();
    assert_eq!(names(&db), (strs(&["basic_note"]), strs(&[])));
}

#[test]
fn todo_format() {
    let path = db_path("todo");
    apply(&path, &[TODO]);
    let db = Database::open(&path).unwrap();
    assert_eq!(
        names(&db),
        (strs(&["todo_task"]), strs(&["todo_status", "todo_tag"]))
    );
}

#[test]
fn diary_format() {
    let path = db_path("diary");
    apply(&path, &[DIARY]);
    let db = Database::open(&path).unwrap();
    assert_eq!(names(&db), (strs(&["diary_entry"]), strs(&["diary_tag"])));
}

#[test]
fn personal_table_is_ignored() {
    let path = db_path("personal");
    apply(
        &path,
        &[
            BASIC,
            "CREATE TABLE memo (key TEXT PRIMARY KEY NOT NULL, text TEXT, label TEXT NOT NULL)",
        ],
    );
    let db = Database::open(&path).unwrap();
    assert_eq!(names(&db), (strs(&["basic_note"]), strs(&[])));
}

#[test]
fn nullable_label_is_not_choice() {
    let path = db_path("nullable_label");
    apply(
        &path,
        &["CREATE TABLE t (id TEXT PRIMARY KEY NOT NULL, label TEXT)"],
    );
    let db = Database::open(&path).unwrap();
    assert_eq!(names(&db), (strs(&[]), strs(&[])));
}

#[test]
fn nullable_id_is_neither_note_nor_choice() {
    let path = db_path("nullable_id");
    apply(
        &path,
        &[
            "CREATE TABLE n (id TEXT PRIMARY KEY, title TEXT, body TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
             CREATE TABLE c (id TEXT PRIMARY KEY, label TEXT NOT NULL)",
        ],
    );
    let db = Database::open(&path).unwrap();
    assert_eq!(names(&db), (strs(&[]), strs(&[])));
}

#[test]
fn without_rowid_and_strict_tables_are_recognised_without_explicit_not_null() {
    let path = db_path("implicit_not_null");
    apply(
        &path,
        &[
            "CREATE TABLE n (id TEXT PRIMARY KEY, title TEXT, body TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL) WITHOUT ROWID;
             CREATE TABLE c (id TEXT PRIMARY KEY, label TEXT NOT NULL) STRICT",
        ],
    );
    let db = Database::open(&path).unwrap();
    assert_eq!(names(&db), (strs(&["n"]), strs(&["c"])));
}

#[test]
fn table_with_both_shapes_is_note_only() {
    let path = db_path("both");
    apply(
        &path,
        &["CREATE TABLE both_t (
            id TEXT PRIMARY KEY NOT NULL,
            title TEXT,
            body TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            label TEXT NOT NULL
        )"],
    );
    let db = Database::open(&path).unwrap();
    assert_eq!(names(&db), (strs(&["both_t"]), strs(&[])));
}

#[test]
fn catalog_reflects_table_created_after_open() {
    let path = db_path("stale");
    apply(&path, &[BASIC]);
    let db = Database::open(&path).unwrap();
    assert_eq!(names(&db), (strs(&["basic_note"]), strs(&[])));

    apply(&path, &[TODO]);
    assert_eq!(
        names(&db),
        (
            strs(&["basic_note", "todo_task"]),
            strs(&["todo_status", "todo_tag"])
        )
    );
}

#[test]
fn virtual_table_with_unknown_module_is_ignored() {
    let path = db_path("vtab");
    apply(&path, &[BASIC]);
    let conn = Connection::open(&path).unwrap();
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, false)
        .unwrap();
    conn.execute_batch(
        "PRAGMA writable_schema = ON;
         INSERT INTO sqlite_master (type, name, tbl_name, rootpage, sql)
         VALUES ('table', 'v', 'v', 0, 'CREATE VIRTUAL TABLE v USING nosuchmod()');",
    )
    .unwrap();
    drop(conn);
    let db = Database::open(&path).unwrap();
    assert_eq!(names(&db), (strs(&["basic_note"]), strs(&[])));
}

#[test]
fn view_on_missing_table_is_ignored() {
    let path = db_path("broken_view");
    apply(&path, &[BASIC, "CREATE VIEW v AS SELECT * FROM gone"]);
    let db = Database::open(&path).unwrap();
    assert_eq!(names(&db), (strs(&["basic_note"]), strs(&[])));
}

#[test]
fn non_sqlite_file_is_reported_as_sqlite_error() {
    let path = db_path("not_sqlite");
    std::fs::write(&path, "this is not a database\n".repeat(200)).unwrap();
    let Err(notesql::OpenError::Sqlite(e)) = Database::open(&path) else {
        panic!("expected a sqlite error");
    };
    assert_eq!(e.code(), Some(26));
}

#[test]
fn catalog_reflects_table_dropped_after_open() {
    let path = db_path("dropped");
    apply(&path, &[TODO]);
    let db = Database::open(&path).unwrap();
    assert_eq!(
        names(&db),
        (strs(&["todo_task"]), strs(&["todo_status", "todo_tag"]))
    );

    apply(&path, &["DROP TABLE todo_task_tag; DROP TABLE todo_tag;"]);
    assert_eq!(names(&db), (strs(&["todo_task"]), strs(&["todo_status"])));
}

#[test]
fn open_missing_file_fails_without_creating_it() {
    let path = db_path("open_missing");
    let Err(notesql::OpenError::Sqlite(e)) = Database::open(&path) else {
        panic!("expected a sqlite error");
    };
    assert_eq!(e.code(), Some(14));
    assert!(!path.exists());
}

#[test]
fn empty_path_is_rejected() {
    assert!(matches!(
        Database::open(""),
        Err(notesql::OpenError::EmptyPath)
    ));
    assert!(matches!(
        Database::create(""),
        Err(notesql::OpenError::EmptyPath)
    ));
}

#[test]
fn path_starting_with_file_scheme_is_not_a_uri() {
    let Err(notesql::OpenError::Sqlite(e)) = Database::open("file:missing.db?mode=memory") else {
        panic!("expected a sqlite error");
    };
    assert_eq!(e.code(), Some(14));
}

#[test]
fn create_makes_an_empty_database() {
    let path = db_path("create_new");
    let db = Database::create(&path).unwrap();
    assert_eq!(names(&db), (strs(&[]), strs(&[])));
    assert!(path.exists());
}

#[test]
fn create_opens_an_existing_file() {
    let path = db_path("create_existing");
    apply(&path, &[BASIC]);
    let db = Database::create(&path).unwrap();
    assert_eq!(names(&db), (strs(&["basic_note"]), strs(&[])));
}

#[test]
fn held_snapshot_is_unchanged_when_catalog_refreshes() {
    let path = db_path("snapshot");
    apply(&path, &[BASIC]);
    let db = Database::open(&path).unwrap();
    let before = db.catalog().unwrap();

    apply(&path, &[TODO]);
    let after = db.catalog().unwrap();

    let note_names = |c: &notesql::schema::Catalog| -> Vec<String> {
        c.note_schemas()
            .iter()
            .map(|s| s.table().to_string())
            .collect()
    };
    assert_eq!(note_names(&before), strs(&["basic_note"]));
    assert_eq!(note_names(&after), strs(&["basic_note", "todo_task"]));
}

type NameAndKind = (String, PropertyKind);

fn scalar(scalar_type: ScalarType) -> PropertyKind {
    PropertyKind::Scalar(scalar_type)
}

fn single_choice(table: &str) -> PropertyKind {
    let table = TableName::new(table);
    let cardinality = Cardinality::Single;
    PropertyKind::Choice { table, cardinality }
}

fn single_relation(table: &str) -> PropertyKind {
    let table = TableName::new(table);
    let cardinality = Cardinality::Single;
    PropertyKind::Relation { table, cardinality }
}

fn kind_of<'a>(properties: &'a [NameAndKind], name: &str) -> &'a PropertyKind {
    let found = properties.iter().find(|(property, _)| property == name);
    &found.unwrap().1
}

fn is_multiple_choice(kind: &PropertyKind, target: &str, via: &str) -> bool {
    matches!(kind, PropertyKind::Choice { table, cardinality: Cardinality::Multiple { junction_table } }
        if table.as_str() == target && junction_table.as_str() == via)
}

fn is_multiple_relation(kind: &PropertyKind, target: &str, via: &str) -> bool {
    matches!(kind, PropertyKind::Relation { table, cardinality: Cardinality::Multiple { junction_table } }
        if table.as_str() == target && junction_table.as_str() == via)
}

fn properties_of(db: &Database, table: &str) -> Vec<NameAndKind> {
    let catalog = db.catalog().unwrap();
    let found = catalog
        .note_schemas()
        .iter()
        .find(|s| s.table().as_str() == table)
        .unwrap();
    found
        .properties()
        .iter()
        .map(|p| (p.name().to_string(), p.kind().clone()))
        .collect()
}

fn property_names(properties: &[NameAndKind]) -> Vec<&str> {
    properties.iter().map(|(name, _)| name.as_str()).collect()
}

#[test]
fn basic_format_has_no_properties() {
    let path = db_path("basic_props");
    apply(&path, &[BASIC]);
    let db = Database::open(&path).unwrap();
    assert_eq!(properties_of(&db, "basic_note"), []);
}

#[test]
fn todo_format_properties() {
    let path = db_path("todo_props");
    apply(&path, &[TODO]);
    let db = Database::open(&path).unwrap();
    let properties = properties_of(&db, "todo_task");
    assert_eq!(
        property_names(&properties),
        ["status", "due_at", "completed_at", "tag"]
    );
    assert_eq!(
        kind_of(&properties, "status"),
        &single_choice("todo_status")
    );
    assert_eq!(
        kind_of(&properties, "due_at"),
        &scalar(ScalarType::Timestamp)
    );
    assert_eq!(
        kind_of(&properties, "completed_at"),
        &scalar(ScalarType::Timestamp)
    );
    let kind = kind_of(&properties, "tag");
    assert!(
        is_multiple_choice(kind, "todo_tag", "todo_task_tag"),
        "{kind:?}"
    );
}

#[test]
fn diary_format_properties() {
    let path = db_path("diary_props");
    apply(&path, &[DIARY]);
    let db = Database::open(&path).unwrap();
    let properties = properties_of(&db, "diary_entry");
    assert_eq!(property_names(&properties), ["entry_date", "mood", "tag"]);
    assert_eq!(
        kind_of(&properties, "entry_date"),
        &scalar(ScalarType::Date)
    );
    assert_eq!(kind_of(&properties, "mood"), &scalar(ScalarType::Text));
    let kind = kind_of(&properties, "tag");
    assert!(
        is_multiple_choice(kind, "diary_tag", "diary_entry_tag"),
        "{kind:?}"
    );
}

#[test]
fn properties_with_relations_self_links_and_unusual_foreign_keys() {
    let path = db_path("unusual_foreign_keys");
    let note = |name: &str, extra: &str| {
        format!(
            "CREATE TABLE {name} (
                id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL{extra}
            );"
        )
    };
    apply(
        &path,
        &[
            "CREATE TABLE Kind (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL UNIQUE);",
            &note("project", ""),
            &note(
                "task",
                ", score REAL, kind TEXT REFERENCES kind, kind_label TEXT REFERENCES kind(label),
                 twice TEXT REFERENCES kind(id) REFERENCES project(id), owner TEXT REFERENCES project(id),
                 ref_a TEXT, ref_b TEXT, FOREIGN KEY (ref_a, ref_b) REFERENCES project(id, title)",
            ),
            "CREATE TABLE task_related (
                owner TEXT NOT NULL REFERENCES task(id),
                related TEXT NOT NULL REFERENCES task(id)
            );
            CREATE TABLE task_project (
                owner TEXT NOT NULL REFERENCES task(id),
                project TEXT NOT NULL REFERENCES project(id),
                note TEXT
            );",
        ],
    );
    let db = Database::open(&path).unwrap();
    let properties = properties_of(&db, "task");
    assert_eq!(
        property_names(&properties),
        [
            "score",
            "kind",
            "kind_label",
            "twice",
            "owner",
            "ref_a",
            "ref_b",
            "project",
            "related"
        ]
    );
    let single_valued = [
        ("score", scalar(ScalarType::Number)),
        ("kind", single_choice("Kind")),
        ("kind_label", scalar(ScalarType::Text)),
        ("twice", scalar(ScalarType::Text)),
        ("owner", single_relation("project")),
        ("ref_a", scalar(ScalarType::Text)),
        ("ref_b", scalar(ScalarType::Text)),
    ];
    for (name, expected) in single_valued {
        assert_eq!(kind_of(&properties, name), &expected, "{name}");
    }
    let expected = [
        ("related", "task", "task_related"),
        ("project", "project", "task_project"),
    ];
    for (name, target, via) in expected {
        let kind = kind_of(&properties, name);
        assert!(is_multiple_relation(kind, target, via), "{kind:?}");
    }
    assert!(properties_of(&db, "project").is_empty());
}

fn note_table_sql(name: &str) -> String {
    format!(
        "CREATE TABLE {name} (
            id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL
        );"
    )
}

fn catalog_after(name: &str, sqls: &[&str]) -> Database {
    support::open_with("catalog", name, sqls).0
}

#[test]
fn junction_without_owner_column_gives_no_property() {
    let tag = "CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);";
    let db = catalog_after(
        "no_owner",
        &[
            tag,
            &note_table_sql("task"),
            "CREATE TABLE task_tag (task REFERENCES task(id), tag REFERENCES tag(id));",
        ],
    );
    assert!(properties_of(&db, "task").is_empty());
}

#[test]
fn owner_column_name_ignores_ascii_case() {
    let tag = "CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);";
    let db = catalog_after(
        "upper_owner",
        &[
            tag,
            &note_table_sql("task"),
            "CREATE TABLE task_tag (\"OWNER\" REFERENCES task(id), tag REFERENCES tag(id));",
        ],
    );
    let properties = properties_of(&db, "task");
    assert_eq!(property_names(&properties), ["tag"]);
    assert!(is_multiple_choice(
        kind_of(&properties, "tag"),
        "tag",
        "task_tag"
    ));
}

#[test]
fn owner_referencing_a_choice_table_gives_no_property() {
    let tag = "CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);";
    let db = catalog_after(
        "owner_is_choice",
        &[
            tag,
            &note_table_sql("task"),
            "CREATE TABLE tag_task (owner REFERENCES tag(id), task REFERENCES task(id));",
        ],
    );
    assert!(properties_of(&db, "task").is_empty());
}

#[test]
fn junction_between_the_same_note_table_gives_one_property() {
    let db = catalog_after(
        "self_junction",
        &[
            &note_table_sql("task"),
            "CREATE TABLE task_blocker (owner REFERENCES task(id), blocker REFERENCES task(id));",
        ],
    );
    let properties = properties_of(&db, "task");
    assert_eq!(property_names(&properties), ["blocker"]);
    assert!(is_multiple_relation(
        kind_of(&properties, "blocker"),
        "task",
        "task_blocker"
    ));
}

#[test]
fn tables_and_junction_properties_are_in_name_order() {
    let path = db_path("name_order");
    let note = |name: &str| {
        format!(
            "CREATE TABLE {name} (
                id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL
            );"
        )
    };
    apply(
        &path,
        &[
            "CREATE TABLE tag_b (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
             CREATE TABLE tag_a (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);",
            &note("note_b"),
            &note("note_a"),
            "CREATE TABLE link_b (owner REFERENCES note_a(id), second REFERENCES tag_b(id));
             CREATE TABLE link_a (owner REFERENCES note_a(id), first REFERENCES tag_a(id));",
        ],
    );
    let db = Database::open(&path).unwrap();
    assert_eq!(
        names(&db),
        (strs(&["note_a", "note_b"]), strs(&["tag_a", "tag_b"]))
    );
    let properties = properties_of(&db, "note_a");
    assert_eq!(property_names(&properties), ["first", "second"]);
    let expected = [("first", "tag_a", "link_a"), ("second", "tag_b", "link_b")];
    for (name, target, via) in expected {
        let kind = kind_of(&properties, name);
        assert!(is_multiple_choice(kind, target, via), "{kind:?}");
    }
}

#[test]
fn foreign_key_does_not_affect_same_named_column_of_another_table() {
    let path = db_path("same_column_name");
    let note = |name: &str, status: &str| {
        format!(
            "CREATE TABLE {name} (
                id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL, {status}
            );"
        )
    };
    apply(
        &path,
        &[
            "CREATE TABLE state (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);",
            &note("linked", "status TEXT REFERENCES state(id)"),
            &note("plain", "status TEXT"),
        ],
    );
    let db = Database::open(&path).unwrap();
    let linked = properties_of(&db, "linked");
    assert_eq!(property_names(&linked), ["status"]);
    assert_eq!(kind_of(&linked, "status"), &single_choice("state"));
    let plain = properties_of(&db, "plain");
    assert_eq!(property_names(&plain), ["status"]);
    assert_eq!(kind_of(&plain, "status"), &scalar(ScalarType::Text));
}

#[test]
fn find_note_schema_ignores_ascii_case_and_returns_catalog_spelling() {
    let path = db_path("find_note_schema");
    apply(&path, &[TODO]);
    let db = Database::open(&path).unwrap();
    let catalog = db.catalog().unwrap();
    let schema = catalog.find_note_schema("TODO_Task").unwrap();
    assert_eq!(schema.table().as_str(), "todo_task");
    assert!(catalog.find_note_schema("todo_status").is_none());
    assert!(catalog.find_note_schema("missing").is_none());
}

#[test]
fn choice_table_shaped_like_a_junction_is_choice_only() {
    let db = catalog_after(
        "choice_like_junction",
        &[
            &note_table_sql("task"),
            "CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
             CREATE TABLE task_tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL,
                owner TEXT NOT NULL REFERENCES task(id), tag TEXT NOT NULL REFERENCES tag(id));",
        ],
    );
    assert_eq!(names(&db).1, ["tag", "task_tag"]);
    assert!(properties_of(&db, "task").is_empty());
}
