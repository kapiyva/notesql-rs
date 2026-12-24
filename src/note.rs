mod body;
mod new_note;
mod note_id;
mod note_patch;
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

use self::property::text_of;
use crate::catalog::{NoteSchema, OwnerColumn, PropertyName, PropertySchema, TableName};
use crate::error::InternalSqliteError;
use crate::scalar::{FormattedText, Timestamp};
use crate::sql_util::{quote_identifier, quote_literal};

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

const FIXED_COLUMNS: [&str; 5] = ["id", "title", "body", "created_at", "updated_at"];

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

fn column_properties(properties: &[PropertySchema]) -> impl Iterator<Item = &PropertySchema> {
    properties
        .iter()
        .filter(|property| property.kind().owner_column().is_none())
}

fn notes_sql(table: &TableName, properties: &[PropertySchema], id: Option<&NoteId>) -> String {
    let fixed = FIXED_COLUMNS.iter().map(|name| quote_identifier(name));
    let columns =
        column_properties(properties).map(|property| quote_identifier(property.name().as_str()));
    let selected = fixed.chain(columns).collect::<Vec<_>>().join(", ");
    let filter = match id {
        Some(_) => " WHERE \"id\" = :id",
        None => "",
    };
    let table = quote_identifier(table.as_str());
    format!("SELECT {selected} FROM {table}{filter} ORDER BY \"updated_at\" DESC, \"id\"")
}

struct NoteRow {
    id: SqlValue,
    title: SqlValue,
    body: SqlValue,
    created_at: SqlValue,
    updated_at: SqlValue,
    columns: HashMap<PropertyName, SqlValue>,
}

impl NoteRow {
    fn read(row: &Row, properties: &[PropertySchema]) -> rusqlite::Result<Self> {
        let columns = {
            let to_column = |property: &PropertySchema| {
                let name = property.name().as_str();
                Ok((property.name().clone(), row.get(name)?))
            };
            column_properties(properties)
                .map(to_column)
                .collect::<rusqlite::Result<_>>()?
        };
        Ok(Self {
            id: row.get("id")?,
            title: row.get("title")?,
            body: row.get("body")?,
            created_at: row.get("created_at")?,
            updated_at: row.get("updated_at")?,
            columns,
        })
    }
}

struct RawJunctionProperties {
    ids: HashMap<(PropertyName, NoteId), Vec<String>>,
}

impl RawJunctionProperties {
    fn read(
        conn: &Connection,
        table: &TableName,
        properties: &[PropertySchema],
        id: Option<&NoteId>,
    ) -> Result<Self, InternalSqliteError> {
        let Some(sql) = junctions_sql(table, properties, id) else {
            return Ok(Self::group(Vec::new()));
        };
        let mut stmt = conn.prepare(&sql)?;
        let rows: Vec<JunctionRow> = stmt
            .query_map(
                id_param(&id.map(NoteId::as_str)).as_slice(),
                JunctionRow::read,
            )?
            .collect::<Result<_, _>>()?;
        Ok(Self::group(rows))
    }

    fn group(rows: Vec<JunctionRow>) -> Self {
        let mut ids: HashMap<(PropertyName, NoteId), Vec<String>> = HashMap::new();
        for JunctionRow {
            property,
            owner_id,
            target_id,
        } in rows
        {
            if let (SqlValue::Text(owner_id), SqlValue::Text(target_id)) = (owner_id, target_id) {
                ids.entry((PropertyName::new(property), NoteId::new(owner_id)))
                    .or_default()
                    .push(target_id);
            }
        }
        Self { ids }
    }

    fn ids_of(&self, property: &PropertyName, owner: &NoteId) -> Vec<String> {
        let key = (property.clone(), owner.clone());
        self.ids.get(&key).cloned().unwrap_or_default()
    }
}

struct JunctionRow {
    property: String,
    owner_id: SqlValue,
    target_id: SqlValue,
}

impl JunctionRow {
    fn read(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            property: row.get("property")?,
            owner_id: row.get("owner_id")?,
            target_id: row.get("target_id")?,
        })
    }
}

// 持ち主の列を直接 id と比べると、ノートの id 列の照合順序が使われない
fn junctions_sql(
    table: &TableName,
    properties: &[PropertySchema],
    id: Option<&NoteId>,
) -> Option<String> {
    let filter = match id {
        Some(_) => " AND n.\"id\" = :id",
        None => "",
    };
    let to_select = |(property, owner_column): (&PropertySchema, &OwnerColumn)| {
        let label = quote_literal(property.name().as_str());
        let target = quote_identifier(property.name().as_str());
        let junction = quote_identifier(owner_column.junction_table().as_str());
        let note = quote_identifier(table.as_str());
        let owner = format!("j.{}", quote_identifier(owner_column.name().as_str()));
        format!(
            "SELECT {label} AS property, n.\"id\" AS owner_id, j.{target} AS target_id \
             FROM {junction} j JOIN {note} n ON n.\"id\" = {owner} \
             WHERE typeof({owner}) = 'text'{filter}"
        )
    };
    let selects: Vec<String> = properties
        .iter()
        .filter_map(|p| Some((p, p.kind().owner_column()?)))
        .map(to_select)
        .collect();
    // 値の順序が、他のプロパティの列の照合順序に左右されないようにする
    (!selects.is_empty()).then(|| {
        format!(
            "{} ORDER BY property, owner_id, target_id COLLATE BINARY",
            selects.join(" UNION ALL ")
        )
    })
}

fn timestamp_of(stored: SqlValue) -> FormattedText<Timestamp> {
    FormattedText::parse(text_of(stored).unwrap_or_default(), Timestamp::new)
}

#[cfg(test)]
mod test_support {
    use rusqlite::Connection;

    use super::{PropertyValue, Scalar};
    use crate::catalog::{Catalog, NoteSchema, PropertyName, RawTables};

    const SCHEMA: &str = "
        CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
        CREATE TABLE status (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
        CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            due_at TEXT, due_date TEXT, memo TEXT, score REAL, anything,
            state TEXT REFERENCES status(id), parent TEXT REFERENCES task(id));
        CREATE TABLE task_tag (task TEXT NOT NULL REFERENCES task(id),
            tag TEXT NOT NULL REFERENCES tag(id));
        CREATE TABLE task_link (task TEXT NOT NULL REFERENCES task(id),
            related TEXT NOT NULL REFERENCES task(id));";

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
}

#[cfg(test)]
mod tests {
    use rusqlite::trace::{TraceEvent, TraceEventCodes};
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::catalog::{Catalog, RawTables};
    use crate::choice::ChoiceId;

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
        RawJunctionProperties::group(Vec::new())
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

    fn junction_row(property: &str, owner_id: &str, target_id: &str) -> JunctionRow {
        JunctionRow {
            property: property.to_owned(),
            owner_id: text(owner_id),
            target_id: text(target_id),
        }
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
        let junctions = RawJunctionProperties::group(vec![
            junction_row("tag", "n1", "a"),
            junction_row("tag", "n1", "b"),
            junction_row("tag", "n2", "c"),
            junction_row("related", "n1", "n9"),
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

    #[test]
    fn group_collects_ids_per_property_and_owner_in_row_order() {
        let values = RawJunctionProperties::group(vec![
            junction_row("tag", "n1", "b"),
            junction_row("tag", "n1", "a"),
            junction_row("tag", "n2", "c"),
            junction_row("related", "n1", "z"),
        ]);
        let ids = |property: &str, owner: &str| {
            values.ids_of(&PropertyName::new(property), &NoteId::new(owner))
        };
        assert_eq!(ids("tag", "n1"), ["b", "a"]);
        assert_eq!(ids("tag", "n2"), ["c"]);
        assert_eq!(ids("related", "n1"), ["z"]);
        assert!(ids("tag", "n3").is_empty());
    }

    #[test]
    fn group_leaves_out_non_text_values_and_owners() {
        let tag = |owner_id, target_id| JunctionRow {
            property: "tag".to_owned(),
            owner_id,
            target_id,
        };
        let values = RawJunctionProperties::group(vec![
            tag(text("n1"), text("a")),
            tag(text("n1"), SqlValue::Null),
            tag(text("n1"), SqlValue::Integer(1)),
            tag(text("n1"), text("b")),
            tag(SqlValue::Blob(vec![1]), text("c")),
        ]);
        let ids = values.ids_of(&PropertyName::new("tag"), &NoteId::new("n1"));
        assert_eq!(ids, ["a", "b"]);
    }

    const SCHEMA: &str = "
        CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
        CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL, due REAL);
        CREATE TABLE task_tag (task TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE,
            tag TEXT NOT NULL REFERENCES tag(id) ON DELETE CASCADE);
        CREATE TABLE task_link (task TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE,
            related TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE);
        INSERT INTO tag VALUES ('a', 'A'), ('b', 'B');
        INSERT INTO task VALUES
            ('t1', NULL, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 1.5),
            ('t2', NULL, '', '2026-01-02T00:00:00Z', '2026-01-01T00:00:00Z', NULL),
            ('t3', NULL, '', '2026-01-03T00:00:00Z', '2026-01-01T00:00:00Z', NULL);
        INSERT INTO task_tag VALUES ('t1', 'a'), ('t1', 'b'), ('t2', 'b'), ('t3', 'a');
        INSERT INTO task_link VALUES ('t1', 't2'), ('t2', 't3');";

    fn traced_statements(conn: &mut Connection) -> Arc<Mutex<Vec<String>>> {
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
}
