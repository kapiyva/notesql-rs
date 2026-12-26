use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, Row};
use std::collections::HashMap;

use super::{NoteId, PropertyValue, id_param};
use crate::error::InternalSqliteError;
use crate::schema::{JUNCTION_OWNER_COLUMN, NoteSchema, PropertyName, PropertySchema, TableName};
use crate::sql_util::{quote_identifier, quote_literal};

pub(super) struct RawJunctionProperties {
    ids: HashMap<(PropertyName, NoteId), Vec<String>>,
}

impl RawJunctionProperties {
    pub(super) fn read(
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

    pub(super) fn ids_of(&self, property: &PropertyName, owner: &NoteId) -> Vec<String> {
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
    let to_select = |(property_schema, junction_table): (&PropertySchema, &TableName)| {
        let label = quote_literal(property_schema.name().as_str());
        let target = quote_identifier(property_schema.name().as_str());
        let junction = quote_identifier(junction_table.as_str());
        let note = quote_identifier(table.as_str());
        let owner = format!("j.{}", quote_identifier(JUNCTION_OWNER_COLUMN));
        format!(
            "SELECT {label} AS property, n.\"id\" AS owner_id, j.{target} AS target_id \
             FROM {junction} j JOIN {note} n ON n.\"id\" = {owner} \
             WHERE typeof({owner}) = 'text'{filter}"
        )
    };
    let selects: Vec<String> = properties
        .iter()
        .filter_map(|p| Some((p, p.kind().junction_table()?)))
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

pub(super) fn write_junctions(
    conn: &Connection,
    schema: &NoteSchema,
    id: &NoteId,
    properties: &HashMap<PropertyName, PropertyValue>,
) -> Result<(), InternalSqliteError> {
    for property_schema in schema.properties() {
        let Some(junction_table) = property_schema.kind().junction_table() else {
            continue;
        };
        let Some(ids) = properties
            .get(property_schema.name())
            .and_then(PropertyValue::target_ids)
        else {
            continue;
        };
        write_junction(
            conn,
            schema.table(),
            id,
            junction_table,
            property_schema.name(),
            &ids,
        )?;
    }
    Ok(())
}

// 持ち主の行の決め方は junctions_sql と同じ。残る行のほかのカラムを保つため、差分だけを書く
fn write_junction(
    conn: &Connection,
    table: &TableName,
    id: &NoteId,
    junction_table: &TableName,
    target: &PropertyName,
    ids: &[&str],
) -> Result<(), InternalSqliteError> {
    let junction = quote_identifier(junction_table.as_str());
    let owner = quote_identifier(JUNCTION_OWNER_COLUMN);
    let target = quote_identifier(target.as_str());
    let note = quote_identifier(table.as_str());
    let literals = ids.iter().map(|id| quote_literal(id)).collect::<Vec<_>>();
    let id = Some(id.as_str());
    let params = id_param(&id);
    // 相手のカラムが NOCASE でも、大文字と小文字だけが違う ID を別のものとして比べる
    let delete = format!(
        "DELETE FROM {junction} AS j WHERE typeof(j.{owner}) = 'text' \
         AND EXISTS (SELECT 1 FROM {note} n WHERE n.\"id\" = j.{owner} AND n.\"id\" = :id) \
         AND (j.{target} IS NULL OR j.{target} COLLATE BINARY NOT IN ({}))",
        literals.join(", ")
    );
    conn.execute(&delete, params.as_slice())?;
    if literals.is_empty() {
        return Ok(());
    }
    let values = literals
        .iter()
        .map(|literal| format!("({literal})"))
        .collect::<Vec<_>>()
        .join(", ");
    // WITH を文の先頭に置くと、同じ名前の中間テーブルが隠れる
    let insert = format!(
        "INSERT OR ABORT INTO {junction} ({owner}, {target}) \
         SELECT o.\"id\", targets.id \
         FROM (WITH targets(id) AS (VALUES {values}) SELECT id FROM targets) AS targets \
         JOIN {note} o ON o.\"id\" = :id \
         WHERE NOT EXISTS (SELECT 1 FROM {junction} AS j JOIN {note} n ON n.\"id\" = j.{owner} \
           WHERE typeof(j.{owner}) = 'text' AND n.\"id\" = :id \
             AND j.{target} COLLATE BINARY = targets.id)"
    );
    conn.execute(&insert, params.as_slice())?;
    Ok(())
}

#[cfg(test)]
pub(super) mod test_support {
    use super::*;

    pub(in crate::note) fn junction_properties(
        rows: &[(&str, &str, &str)],
    ) -> RawJunctionProperties {
        let to_row = |(property, owner_id, target_id): &(&str, &str, &str)| JunctionRow {
            property: (*property).to_owned(),
            owner_id: SqlValue::Text((*owner_id).to_owned()),
            target_id: SqlValue::Text((*target_id).to_owned()),
        };
        RawJunctionProperties::group(rows.iter().map(to_row).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{WRITE_SCHEMA, traced_statements};
    use super::test_support::junction_properties;
    use super::*;

    fn text(value: &str) -> SqlValue {
        SqlValue::Text(value.to_owned())
    }

    #[test]
    fn group_collects_ids_per_property_and_owner_in_row_order() {
        let values = junction_properties(&[
            ("tag", "n1", "b"),
            ("tag", "n1", "a"),
            ("tag", "n2", "c"),
            ("related", "n1", "z"),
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

    fn junction_rows(conn: &Connection) -> Vec<(String, Option<String>, Option<String>)> {
        let mut stmt = conn
            .prepare("SELECT owner, tag, extra FROM task_tag ORDER BY rowid")
            .unwrap();
        stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn row(
        owner: &str,
        tag: Option<&str>,
        extra: Option<&str>,
    ) -> (String, Option<String>, Option<String>) {
        (
            owner.to_owned(),
            tag.map(str::to_owned),
            extra.map(str::to_owned),
        )
    }

    fn write_to(conn: &Connection, id: &str, ids: &[&str]) {
        write_junction_of(conn, "task_tag", id, ids);
    }

    fn write_junction_of(conn: &Connection, junction_table: &str, id: &str, ids: &[&str]) {
        write_junction(
            conn,
            &TableName::new("task"),
            &NoteId::new(id),
            &TableName::new(junction_table),
            &PropertyName::new("tag"),
            ids,
        )
        .unwrap();
    }

    #[test]
    fn junction_write_keeps_the_extra_columns_of_remaining_rows() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(WRITE_SCHEMA).unwrap();
        conn.execute_batch(
            "INSERT INTO task_tag VALUES ('t1', 'a', 'x'), ('t1', 'b', 'y'), ('t2', 'a', 'z');",
        )
        .unwrap();
        write_to(&conn, "t1", &["b", "c"]);
        assert_eq!(
            junction_rows(&conn),
            [
                row("t1", Some("b"), Some("y")),
                row("t2", Some("a"), Some("z")),
                row("t1", Some("c"), None)
            ]
        );
    }

    #[test]
    fn junction_write_keeps_duplicate_rows_that_are_still_wanted() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(WRITE_SCHEMA).unwrap();
        conn.execute_batch("INSERT INTO task_tag VALUES ('t1', 'a', '1'), ('t1', 'a', '2');")
            .unwrap();
        write_to(&conn, "t1", &["a", "b"]);
        assert_eq!(
            junction_rows(&conn),
            [
                row("t1", Some("a"), Some("1")),
                row("t1", Some("a"), Some("2")),
                row("t1", Some("b"), None)
            ]
        );
    }

    #[test]
    fn junction_write_with_no_ids_removes_every_row_of_the_note() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(WRITE_SCHEMA).unwrap();
        conn.execute_batch(
            "INSERT INTO task_tag VALUES ('t1', 'a', NULL), ('t1', NULL, NULL), ('t2', 'a', NULL);",
        )
        .unwrap();
        write_to(&conn, "t1", &[]);
        assert_eq!(junction_rows(&conn), [row("t2", Some("a"), None)]);
    }

    #[test]
    fn junction_write_removes_rows_whose_target_is_null() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(WRITE_SCHEMA).unwrap();
        conn.execute_batch("INSERT INTO task_tag VALUES ('t1', NULL, 'x'), ('t1', 'a', NULL);")
            .unwrap();
        write_to(&conn, "t1", &["a"]);
        assert_eq!(junction_rows(&conn), [row("t1", Some("a"), None)]);
    }

    #[test]
    fn junction_write_quotes_ids() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL);
            CREATE TABLE task_tag (owner TEXT NOT NULL, tag TEXT, extra TEXT);
            INSERT INTO task VALUES ('t1');",
        )
        .unwrap();
        write_to(&conn, "t1", &["it's", "a\"b"]);
        assert_eq!(
            junction_rows(&conn),
            [row("t1", Some("it's"), None), row("t1", Some("a\"b"), None)]
        );
    }

    #[test]
    fn junction_write_works_on_a_junction_table_named_targets() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL);
             CREATE TABLE targets (owner TEXT NOT NULL, tag TEXT);
             INSERT INTO task VALUES ('t1');
             INSERT INTO targets VALUES ('t1', 'a');",
        )
        .unwrap();
        write_junction_of(&conn, "targets", "t1", &["a", "b"]);
        let stored: String = conn
            .query_row(
                "SELECT group_concat(tag) FROM (SELECT tag FROM targets ORDER BY tag)",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, "a,b");
    }

    #[test]
    fn junction_write_matches_the_owner_with_the_collation_of_the_note_id() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL COLLATE NOCASE);
             CREATE TABLE task_tag (owner TEXT NOT NULL, tag TEXT, extra TEXT);
             INSERT INTO task VALUES ('Abc'), ('other');
             INSERT INTO task_tag VALUES ('ABC', 'a', 'x'), ('ABC', 'b', 'y'), ('other', 'b', 'z');",
        )
        .unwrap();
        write_to(&conn, "Abc", &["a"]);
        assert_eq!(
            junction_rows(&conn),
            [
                row("ABC", Some("a"), Some("x")),
                row("other", Some("b"), Some("z"))
            ]
        );
    }

    #[test]
    fn junction_write_statements_do_not_grow_with_the_number_of_ids() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(WRITE_SCHEMA).unwrap();
        let seen = traced_statements(&mut conn);
        write_to(&conn, "t1", &["a"]);
        let few = seen.lock().unwrap().len();
        write_to(&conn, "t1", &["a", "b", "c"]);
        assert_eq!(seen.lock().unwrap().len(), few * 2);
        assert_eq!(few, 2);
    }
}
