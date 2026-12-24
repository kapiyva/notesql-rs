use rusqlite::Connection;
use rusqlite::types::Value as SqlValue;
use std::collections::BTreeMap;

use super::{parameter_name, quote_identifier};
use crate::error::InternalSqliteError;

#[cfg_attr(not(test), expect(dead_code))]
pub(crate) struct ColumnValues(BTreeMap<String, ColumnValue>);

#[cfg_attr(not(test), expect(dead_code))]
enum ColumnValue {
    Value(SqlValue),
    Expression(&'static str),
}

#[cfg_attr(not(test), expect(dead_code))]
impl ColumnValues {
    pub(crate) fn new() -> Self {
        Self(BTreeMap::new())
    }

    pub(crate) fn set(mut self, column: &str, value: impl Into<SqlValue>) -> Self {
        self.0
            .insert(column.to_owned(), ColumnValue::Value(value.into()));
        self
    }

    pub(crate) fn set_expression(mut self, column: &str, expression: &'static str) -> Self {
        self.0
            .insert(column.to_owned(), ColumnValue::Expression(expression));
        self
    }

    pub(crate) fn set_all<'a>(self, values: impl IntoIterator<Item = (&'a str, SqlValue)>) -> Self {
        values
            .into_iter()
            .fold(self, |all, (column, value)| all.set(column, value))
    }

    fn params(&self) -> Vec<(String, &SqlValue)> {
        self.0
            .iter()
            .filter_map(|(column, value)| Some((parameter_name(column), value.bound_value()?)))
            .collect()
    }
}

#[cfg_attr(not(test), expect(dead_code))]
impl ColumnValue {
    fn sql_expression(&self, column: &str) -> String {
        match self {
            Self::Value(_) => parameter_name(column),
            Self::Expression(expression) => (*expression).to_owned(),
        }
    }

    fn bound_value(&self) -> Option<&SqlValue> {
        match self {
            Self::Value(value) => Some(value),
            Self::Expression(_) => None,
        }
    }
}

// OR ABORT の理由は choice::save と同じ
pub(crate) fn insert(
    conn: &Connection,
    table: &str,
    values: &ColumnValues,
) -> Result<(), InternalSqliteError> {
    let columns = values.0.keys().map(|column| quote_identifier(column));
    let expressions = values
        .0
        .iter()
        .map(|(column, value)| value.sql_expression(column));
    let sql = format!(
        "INSERT OR ABORT INTO {} ({}) VALUES ({})",
        quote_identifier(table),
        columns.collect::<Vec<_>>().join(", "),
        expressions.collect::<Vec<_>>().join(", ")
    );
    execute(conn, &sql, &values.params())?;
    Ok(())
}

pub(crate) fn update(
    conn: &Connection,
    table: &str,
    id: &str,
    values: &ColumnValues,
) -> Result<usize, InternalSqliteError> {
    let assignments = values.0.iter().map(|(column, value)| {
        let expression = value.sql_expression(column);
        format!("{} = {expression}", quote_identifier(column))
    });
    let sql = format!(
        "UPDATE OR ABORT {} SET {} WHERE \"id\" = :id",
        quote_identifier(table),
        assignments.collect::<Vec<_>>().join(", ")
    );
    let id = SqlValue::Text(id.to_owned());
    let params = {
        let mut params = values.params();
        params.push((":id".to_owned(), &id));
        params
    };
    execute(conn, &sql, &params)
}

fn execute(
    conn: &Connection,
    sql: &str,
    params: &[(String, &SqlValue)],
) -> Result<usize, InternalSqliteError> {
    let params: Vec<(&str, &SqlValue)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), *value))
        .collect();
    Ok(conn.execute(sql, params.as_slice())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEMA: &str =
        "CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, \"we\"\"ird col\" TEXT, \
        日本語 TEXT, other TEXT);
        INSERT INTO task VALUES ('t1', 'a', 'b', 'c'), ('t2', 'a', 'b', 'c');";

    fn open() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        conn
    }

    fn row(conn: &Connection, id: &str) -> (Option<String>, Option<String>, Option<String>) {
        conn.query_row(
            "SELECT \"we\"\"ird col\", 日本語, other FROM task WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap()
    }

    #[test]
    fn columns_that_need_quoting_and_japanese_columns_can_be_written() {
        let conn = open();
        let values = ColumnValues::new()
            .set("id", "t3".to_owned())
            .set("we\"ird col", "x".to_owned())
            .set("日本語", "y".to_owned());
        insert(&conn, "task", &values).unwrap();
        assert_eq!(row(&conn, "t3"), (Some("x".into()), Some("y".into()), None));
    }

    #[test]
    fn none_is_written_as_null() {
        let conn = open();
        let values = ColumnValues::new().set("other", None::<String>);
        update(&conn, "task", "t1", &values).unwrap();
        assert_eq!(row(&conn, "t1").2, None);
    }

    #[test]
    fn an_expression_is_evaluated_by_sqlite() {
        let conn = open();
        let values = ColumnValues::new().set_expression("other", "upper('x')");
        update(&conn, "task", "t1", &values).unwrap();
        assert_eq!(row(&conn, "t1").2, Some("X".into()));
    }

    #[test]
    fn update_changes_only_the_given_columns_of_the_given_row() {
        let conn = open();
        let values = ColumnValues::new().set("日本語", "z".to_owned());
        let changed = update(&conn, "task", "t1", &values).unwrap();
        assert_eq!(changed, 1);
        assert_eq!(
            row(&conn, "t1"),
            (Some("a".into()), Some("z".into()), Some("c".into()))
        );
        assert_eq!(
            row(&conn, "t2"),
            (Some("a".into()), Some("b".into()), Some("c".into()))
        );
    }

    #[test]
    fn update_reports_zero_rows_for_a_missing_id() {
        let conn = open();
        let values = ColumnValues::new().set("other", "z".to_owned());
        assert_eq!(update(&conn, "task", "none", &values).unwrap(), 0);
    }

    #[test]
    fn set_all_writes_every_given_column() {
        let conn = open();
        let text = |text: &str| SqlValue::Text(text.to_owned());
        let values = ColumnValues::new()
            .set_all([("other", text("x")), ("日本語", text("y"))])
            .set("we\"ird col", None::<String>);
        update(&conn, "task", "t1", &values).unwrap();
        assert_eq!(row(&conn, "t1"), (None, Some("y".into()), Some("x".into())));
    }
}
