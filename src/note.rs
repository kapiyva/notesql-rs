mod body;
mod junction;
mod new_note;
mod note_id;
mod note_patch;
mod note_row;
mod property;
mod property_input;
mod title;

pub use body::Body;
pub use new_note::NewNote;
pub use note_id::NoteId;
pub use note_patch::NotePatch;
pub use property::{ClearPropertyError, Property, PropertyValue, Scalar, SetPropertyError};
pub use property_input::PropertyInput;
pub use title::Title;

use rusqlite::types::ToSql;
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, Row};
use std::collections::HashMap;

use self::junction::{RawJunctionProperties, write_junctions};
use self::note_row::{NoteRow, notes_sql};
use self::property::text_of;
use crate::error::InternalSqliteError;
use crate::scalar::{FormattedText, Timestamp};
use crate::schema::{NoteSchema, PropertyName, PropertySchema, TableName};
use crate::sql_util::{self, ColumnValues, quote_identifier};

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    id: NoteId,
    title: Option<Title>,
    body: Body,
    created_at: FormattedText<Timestamp>,
    updated_at: FormattedText<Timestamp>,
    properties: Vec<Property>,
}

impl Note {
    pub fn id(&self) -> &NoteId {
        &self.id
    }

    pub fn title(&self) -> Option<&Title> {
        self.title.as_ref()
    }

    pub fn body(&self) -> &Body {
        &self.body
    }

    pub fn created_at(&self) -> &FormattedText<Timestamp> {
        &self.created_at
    }

    pub fn updated_at(&self) -> &FormattedText<Timestamp> {
        &self.updated_at
    }

    /// スキーマのプロパティと同じ順に並ぶ
    pub fn properties(&self) -> &[Property] {
        &self.properties
    }

    fn parse(
        row: NoteRow,
        schemas: &[PropertySchema],
        junctions: &RawJunctionProperties,
    ) -> Option<Self> {
        let NoteRow {
            id,
            title,
            body,
            created_at,
            updated_at,
            mut columns,
        } = row;
        let SqlValue::Text(id) = id else {
            return None;
        };
        let id = NoteId::new(id);
        let properties = {
            let to_property = |schema: &PropertySchema| {
                let column = || columns.remove(schema.name()).unwrap_or(SqlValue::Null);
                let junction_ids = || junctions.ids_of(schema.name(), &id);
                let value = PropertyValue::parse(schema.kind(), column, junction_ids);
                Property::new(schema.name().clone(), value)
            };
            schemas.iter().map(to_property).collect()
        };
        Some(Self {
            id,
            title: text_of(title).map(Title::new),
            body: text_of(body).map(Body::new).unwrap_or_default(),
            created_at: timestamp_of(created_at),
            updated_at: timestamp_of(updated_at),
            properties,
        })
    }
}

pub(crate) fn select_all(
    conn: &Connection,
    schema: &NoteSchema,
) -> Result<Vec<Note>, InternalSqliteError> {
    select_notes(conn, schema, None)
}

pub(crate) fn select_one(
    conn: &Connection,
    schema: &NoteSchema,
    id: &NoteId,
) -> Result<Option<Note>, InternalSqliteError> {
    Ok(select_notes(conn, schema, Some(id))?.pop())
}

pub(crate) fn insert(
    conn: &Connection,
    id: &NoteId,
    new: &NewNote,
) -> Result<(), InternalSqliteError> {
    let values = ColumnValues::new()
        .set("id", id.as_str().to_owned())
        .set("title", new.title().map(|title| title.as_str().to_owned()))
        .set("body", new.body().as_str().to_owned())
        .set_expression("created_at", Timestamp::NOW_SQL)
        .set_expression("updated_at", Timestamp::NOW_SQL)
        .set_all(property_columns(new.properties()));
    sql_util::insert(conn, new.schema().table().as_str(), &values)?;
    write_junctions(conn, new.schema(), id, new.properties())
}

pub(crate) fn update(
    conn: &Connection,
    id: &NoteId,
    patch: &NotePatch,
) -> Result<usize, InternalSqliteError> {
    let mut values = ColumnValues::new()
        .set_expression("updated_at", Timestamp::NOW_SQL)
        .set_all(property_columns(patch.properties()));
    if let Some(title) = patch.title_change() {
        values = values.set("title", title.map(|title| title.as_str().to_owned()));
    }
    if let Some(body) = patch.body_change() {
        values = values.set("body", body.as_str().to_owned());
    }
    let updated = sql_util::update(conn, patch.schema().table().as_str(), id.as_str(), &values)?;
    write_junctions(conn, patch.schema(), id, patch.properties())?;
    Ok(updated)
}

pub(crate) fn delete(
    conn: &Connection,
    table: &TableName,
    id: &NoteId,
) -> Result<usize, InternalSqliteError> {
    let sql = format!(
        "DELETE FROM {} WHERE \"id\" = :id",
        quote_identifier(table.as_str())
    );
    Ok(conn.execute(&sql, id_param(&Some(id.as_str())).as_slice())?)
}

fn property_columns(
    properties: &HashMap<PropertyName, PropertyValue>,
) -> impl Iterator<Item = (&str, SqlValue)> {
    properties
        .iter()
        .filter_map(|(name, value)| Some((name.as_str(), value.to_column_value()?)))
}

fn select_notes(
    conn: &Connection,
    schema: &NoteSchema,
    id: Option<&NoteId>,
) -> Result<Vec<Note>, InternalSqliteError> {
    let properties = schema.properties();
    let junctions = RawJunctionProperties::read(conn, schema.table(), properties, id)?;
    let sql = notes_sql(schema.table(), properties, id);
    let mut stmt = conn.prepare(&sql)?;
    let to_note = |row: &Row| -> rusqlite::Result<Option<Note>> {
        let row = NoteRow::read(row, properties)?;
        Ok(Note::parse(row, properties, &junctions))
    };
    let notes = stmt
        .query_map(id_param(&id.map(NoteId::as_str)).as_slice(), to_note)?
        .filter_map(Result::transpose)
        .collect::<Result<_, _>>()?;
    Ok(notes)
}

fn id_param<'a>(id: &'a Option<&'a str>) -> Vec<(&'static str, &'a dyn ToSql)> {
    id.iter().map(|id| (":id", id as &dyn ToSql)).collect()
}

fn timestamp_of(stored: SqlValue) -> FormattedText<Timestamp> {
    FormattedText::parse(text_of(stored).unwrap_or_default(), Timestamp::new)
}

#[cfg(test)]
mod test_support {
    use rusqlite::Connection;
    use rusqlite::trace::{TraceEvent, TraceEventCodes};
    use std::sync::{Arc, Mutex};

    use super::{PropertyValue, Scalar};
    use crate::schema::{Catalog, NoteSchema, PropertyName, RawTables};

    const SCHEMA: &str = "
        CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
        CREATE TABLE status (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
        CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            due_at TEXT, due_date TEXT, memo TEXT, score REAL, anything,
            state TEXT REFERENCES status(id), parent TEXT REFERENCES task(id));
        CREATE TABLE task_tag (owner TEXT NOT NULL REFERENCES task(id),
            tag TEXT NOT NULL REFERENCES tag(id));
        CREATE TABLE task_link (owner TEXT NOT NULL REFERENCES task(id),
            related TEXT NOT NULL REFERENCES task(id));";

    pub(super) const WRITE_SCHEMA: &str = "
        CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
        CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL, \"my col\" TEXT DEFAULT 'dflt');
        CREATE TABLE task_tag (owner TEXT NOT NULL REFERENCES task(id), tag TEXT, extra TEXT);
        INSERT INTO tag VALUES ('a', 'A'), ('b', 'B'), ('c', 'C');
        INSERT INTO task VALUES
            ('t1', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL),
            ('t2', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL);";

    pub(super) fn schema() -> NoteSchema {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        let catalog = Catalog::parse(RawTables::read(&conn).unwrap());
        catalog.find_note_schema("task").unwrap().clone()
    }

    pub(super) fn name(value: &str) -> PropertyName {
        PropertyName::new(value)
    }

    pub(super) fn text(value: &str) -> PropertyValue {
        PropertyValue::Scalar(Some(Scalar::Text(value.to_owned())))
    }

    pub(super) fn traced_statements(conn: &mut Connection) -> Arc<Mutex<Vec<String>>> {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        let record = move |event: TraceEvent<'_>| {
            if let TraceEvent::Stmt(_, sql) = event {
                sink.lock().unwrap().push(sql.to_owned());
            }
        };
        conn.trace_v2(TraceEventCodes::SQLITE_TRACE_STMT, Some(record))
            .unwrap();
        seen
    }
}

#[cfg(test)]
mod tests {
    use super::junction::test_support::junction_properties;
    use super::test_support::{WRITE_SCHEMA, traced_statements};
    use super::*;
    use crate::choice::ChoiceId;
    use crate::schema::{Catalog, RawTables};

    fn text(value: &str) -> SqlValue {
        SqlValue::Text(value.to_owned())
    }

    fn fixed(id: SqlValue, title: SqlValue, body: SqlValue) -> NoteRow {
        NoteRow {
            id,
            title,
            body,
            created_at: text("2026-12-09T09:30:00Z"),
            updated_at: text("2026-12-09T09:31:00Z"),
            columns: HashMap::new(),
        }
    }

    fn no_junctions() -> RawJunctionProperties {
        junction_properties(&[])
    }

    fn valid_fixed() -> NoteRow {
        fixed(text("n1"), text("T"), text("B"))
    }

    #[test]
    fn fixed_columns_become_a_note_without_properties() {
        let note = Note::parse(valid_fixed(), &[], &no_junctions()).unwrap();
        assert_eq!(note.id().as_str(), "n1");
        assert_eq!(note.title().map(Title::as_str), Some("T"));
        assert_eq!(note.body().as_str(), "B");
        let valid = |s: &str| FormattedText::Valid(Timestamp::new(s).unwrap());
        assert_eq!(note.created_at(), &valid("2026-12-09T09:30:00Z"));
        assert_eq!(note.updated_at(), &valid("2026-12-09T09:31:00Z"));
        assert!(note.properties().is_empty());
    }

    #[test]
    fn title_reads_null_as_none_numbers_as_text_and_blobs_as_lossy_text() {
        let title = |stored| {
            let values = fixed(text("n1"), stored, text("B"));
            let note = Note::parse(values, &[], &no_junctions()).unwrap();
            note.title().map(|t| t.as_str().to_owned())
        };
        assert_eq!(title(SqlValue::Null), None);
        assert_eq!(title(SqlValue::Integer(7)), Some("7".to_owned()));
        assert_eq!(title(SqlValue::Real(1.5)), Some("1.5".to_owned()));
        assert_eq!(
            title(SqlValue::Blob(vec![b'a', 0xff])),
            Some("a\u{fffd}".to_owned())
        );
    }

    #[test]
    fn body_reads_numbers_as_text_and_blobs_as_lossy_text() {
        let body = |stored| {
            let values = fixed(text("n1"), SqlValue::Null, stored);
            Note::parse(values, &[], &no_junctions())
                .unwrap()
                .body()
                .as_str()
                .to_owned()
        };
        assert_eq!(body(SqlValue::Integer(7)), "7");
        assert_eq!(body(SqlValue::Blob(vec![b'a', 0xff])), "a\u{fffd}");
        assert_eq!(body(SqlValue::Null), "");
    }

    #[test]
    fn a_row_whose_id_is_not_text_is_not_a_note() {
        for id in [
            SqlValue::Null,
            SqlValue::Integer(1),
            SqlValue::Blob(vec![1]),
        ] {
            let values = fixed(id, text("T"), text("B"));
            assert_eq!(Note::parse(values, &[], &no_junctions()), None);
        }
    }

    #[test]
    fn created_at_and_updated_at_follow_the_timestamp_rules() {
        let created = |stored| {
            let mut values = valid_fixed();
            values.created_at = stored;
            Note::parse(values, &[], &no_junctions())
                .unwrap()
                .created_at()
                .clone()
        };
        let malformed = |s: &str| FormattedText::Malformed { raw: s.to_owned() };
        assert_eq!(
            created(text("2026-12-09 09:30:00")),
            malformed("2026-12-09 09:30:00")
        );
        assert_eq!(
            created(SqlValue::Integer(1_700_000_000)),
            malformed("1700000000")
        );
        assert_eq!(created(SqlValue::Real(1.5)), malformed("1.5"));
        assert_eq!(created(SqlValue::Null), malformed(""));
        assert_eq!(
            created(SqlValue::Blob(b"2026-12-09T09:30:00Z".to_vec())),
            FormattedText::Valid(Timestamp::new("2026-12-09T09:30:00Z").unwrap())
        );
        assert_eq!(
            created(SqlValue::Blob(vec![b'a', 0xff])),
            malformed("a\u{fffd}")
        );

        let mut values = valid_fixed();
        values.updated_at = SqlValue::Blob(b"x".to_vec());
        let note = Note::parse(values, &[], &no_junctions()).unwrap();
        assert_eq!(note.updated_at(), &malformed("x"));
    }

    fn task_schema(conn: &Connection) -> NoteSchema {
        let catalog = Catalog::parse(RawTables::read(conn).unwrap());
        catalog.find_note_schema("task").unwrap().clone()
    }

    #[test]
    fn properties_follow_the_schema_order_and_junction_values_follow_name_and_owner() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        let schema = task_schema(&conn);
        let junctions = junction_properties(&[
            ("tag", "n1", "a"),
            ("tag", "n1", "b"),
            ("tag", "n2", "c"),
            ("related", "n1", "n9"),
        ]);
        let mut values = valid_fixed();
        values
            .columns
            .insert(PropertyName::new("due"), SqlValue::Integer(3));
        let note = Note::parse(values, schema.properties(), &junctions).unwrap();
        let names: Vec<&str> = note
            .properties()
            .iter()
            .map(|p| p.name().as_str())
            .collect();
        let expected: Vec<&str> = schema
            .properties()
            .iter()
            .map(|p| p.name().as_str())
            .collect();
        assert_eq!(names, expected);
        let value_of = |property: &str| {
            let found = note
                .properties()
                .iter()
                .find(|p| p.name().as_str() == property);
            found.unwrap().value().clone()
        };
        assert_eq!(
            value_of("tag"),
            PropertyValue::Choices(vec![ChoiceId::new("a"), ChoiceId::new("b")])
        );
        assert_eq!(
            value_of("related"),
            PropertyValue::Relations(vec![NoteId::new("n9")])
        );
        assert_eq!(
            value_of("due"),
            PropertyValue::Scalar(Some(Scalar::Number(crate::scalar::Number::integer(3))))
        );
    }

    #[test]
    fn non_text_single_reference_column_is_none() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
             CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL, status TEXT REFERENCES tag(id));",
        )
        .unwrap();
        let schema = task_schema(&conn);
        let mut values = valid_fixed();
        values
            .columns
            .insert(PropertyName::new("status"), SqlValue::Integer(1));
        let note = Note::parse(values, schema.properties(), &no_junctions()).unwrap();
        assert_eq!(note.properties()[0].value(), &PropertyValue::Choice(None));
    }

    const SCHEMA: &str = "
        CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
        CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL, due REAL);
        CREATE TABLE task_tag (owner TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE,
            tag TEXT NOT NULL REFERENCES tag(id) ON DELETE CASCADE);
        CREATE TABLE task_link (owner TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE,
            related TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE);
        INSERT INTO tag VALUES ('a', 'A'), ('b', 'B');
        INSERT INTO task VALUES
            ('t1', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 1.5),
            ('t2', NULL, '', '2026-01-02T00:00:00Z', '2026-01-01T00:00:00Z', NULL),
            ('t3', NULL, '', '2026-01-03T00:00:00Z', '2026-01-01T00:00:00Z', NULL);
        INSERT INTO task_tag VALUES ('t1', 'a'), ('t1', 'b'), ('t2', 'b'), ('t3', 'a');
        INSERT INTO task_link VALUES ('t1', 't2'), ('t2', 't3');";

    #[test]
    fn queries_do_not_grow_with_the_number_of_notes() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        let catalog = Catalog::parse(RawTables::read(&conn).unwrap());
        let schema = catalog.find_note_schema("task").unwrap();
        let seen = traced_statements(&mut conn);

        let notes = select_all(&conn, schema).unwrap();
        assert_eq!(notes.len(), 3);
        assert_eq!(seen.lock().unwrap().len(), 2);

        seen.lock().unwrap().clear();
        let one = select_one(&conn, schema, &NoteId::new("t1")).unwrap();
        assert!(one.is_some());
        assert_eq!(seen.lock().unwrap().len(), 2);
    }

    #[test]
    fn queries_skip_the_junction_read_without_multi_value_properties() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL, due REAL);
             INSERT INTO task VALUES ('t1', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 1.5);",
        )
        .unwrap();
        let catalog = Catalog::parse(RawTables::read(&conn).unwrap());
        let schema = catalog.find_note_schema("task").unwrap();
        let seen = traced_statements(&mut conn);

        assert_eq!(select_all(&conn, schema).unwrap().len(), 1);
        assert_eq!(seen.lock().unwrap().len(), 1);

        seen.lock().unwrap().clear();
        assert!(
            select_one(&conn, schema, &NoteId::new("t1"))
                .unwrap()
                .is_some()
        );
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    fn text_value(text: &str) -> PropertyValue {
        PropertyValue::Scalar(Some(Scalar::Text(text.to_owned())))
    }

    fn task_row(
        conn: &Connection,
        id: &str,
    ) -> (Option<String>, String, String, String, Option<String>) {
        conn.query_row(
            "SELECT title, body, created_at, updated_at, \"my col\" FROM task WHERE id = ?1",
            [id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .unwrap()
    }

    #[test]
    fn insert_writes_given_values_and_lets_omitted_columns_use_their_default() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(WRITE_SCHEMA).unwrap();
        let schema = task_schema(&conn);
        let new = NewNote::new(&schema, Some("T"), "B\0x");
        insert(&conn, &NoteId::new("n1"), &new).unwrap();
        let (title, body, created, updated, custom) = task_row(&conn, "n1");
        assert_eq!(title.as_deref(), Some("T"));
        assert_eq!(body, "B\0x");
        assert_eq!(created, updated);
        assert!(Timestamp::new(created).is_ok());
        assert_eq!(custom.as_deref(), Some("dflt"));
    }

    #[test]
    fn insert_writes_a_missing_title_as_null() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(WRITE_SCHEMA).unwrap();
        let schema = task_schema(&conn);
        let new = NewNote::new(&schema, None, "");
        insert(&conn, &NoteId::new("n1"), &new).unwrap();
        assert_eq!(task_row(&conn, "n1").0, None);
    }

    #[test]
    fn insert_writes_properties_named_with_awkward_characters() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(WRITE_SCHEMA).unwrap();
        let schema = task_schema(&conn);
        let new = NewNote::new(&schema, None, "")
            .set("my col", text_value("x"))
            .unwrap();
        insert(&conn, &NoteId::new("n1"), &new).unwrap();
        assert_eq!(task_row(&conn, "n1").4.as_deref(), Some("x"));
        let cleared = NewNote::new(&schema, None, "").clear("my col").unwrap();
        insert(&conn, &NoteId::new("n2"), &cleared).unwrap();
        assert_eq!(task_row(&conn, "n2").4, None);
    }

    #[test]
    fn insert_fails_for_an_existing_id() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(WRITE_SCHEMA).unwrap();
        let schema = task_schema(&conn);
        let new = NewNote::new(&schema, None, "");
        assert!(insert(&conn, &NoteId::new("t1"), &new).is_err());
    }

    #[test]
    fn update_writes_only_the_given_values_and_always_updated_at() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(WRITE_SCHEMA).unwrap();
        conn.execute_batch("UPDATE task SET title = 'old', body = 'keep' WHERE id = 't1';")
            .unwrap();
        let schema = task_schema(&conn);
        let patch = NotePatch::new(&schema).set("my col", "v").unwrap();
        let changed = update(&conn, &NoteId::new("t1"), &patch).unwrap();
        assert_eq!(changed, 1);
        let (title, body, created, updated, custom) = task_row(&conn, "t1");
        assert_eq!((title.as_deref(), body.as_str()), (Some("old"), "keep"));
        assert_eq!(created, "2026-01-01T00:00:00Z");
        assert_ne!(updated, created);
        assert_eq!(custom.as_deref(), Some("v"));
        assert_eq!(task_row(&conn, "t2").3, "2026-01-01T00:00:00Z");
    }

    #[test]
    fn update_can_clear_the_title_and_writes_updated_at_alone() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(WRITE_SCHEMA).unwrap();
        conn.execute_batch("UPDATE task SET title = 'old' WHERE id = 't1';")
            .unwrap();
        let schema = task_schema(&conn);
        let id = NoteId::new("t1");
        update(&conn, &id, &NotePatch::new(&schema)).unwrap();
        assert_eq!(task_row(&conn, "t1").0.as_deref(), Some("old"));
        update(&conn, &id, &NotePatch::new(&schema).clear_title()).unwrap();
        assert_eq!(task_row(&conn, "t1").0, None);
    }

    #[test]
    fn update_and_delete_report_zero_rows_for_a_missing_id() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(WRITE_SCHEMA).unwrap();
        let schema = task_schema(&conn);
        let id = NoteId::new("none");
        let patch = NotePatch::new(&schema);
        assert_eq!(update(&conn, &id, &patch).unwrap(), 0);
        assert_eq!(delete(&conn, schema.table(), &id).unwrap(), 0);
        assert_eq!(
            delete(&conn, schema.table(), &NoteId::new("t1")).unwrap(),
            1
        );
    }

    #[test]
    fn only_properties_with_a_column_value_become_columns() {
        let properties = HashMap::from([
            (PropertyName::new("memo"), text_value("x")),
            (PropertyName::new("due"), PropertyValue::Scalar(None)),
            (PropertyName::new("tags"), PropertyValue::Choices(vec![])),
            (PropertyName::new("links"), PropertyValue::Relations(vec![])),
        ]);
        let columns: HashMap<&str, SqlValue> = property_columns(&properties).collect();
        assert_eq!(
            columns,
            HashMap::from([
                ("memo", SqlValue::Text("x".into())),
                ("due", SqlValue::Null)
            ])
        );
    }
}
