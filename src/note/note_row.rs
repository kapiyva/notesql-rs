use rusqlite::Row;
use rusqlite::types::Value as SqlValue;
use std::collections::HashMap;

use super::NoteId;
use crate::schema::{PropertyName, PropertySchema, TableName};
use crate::sql_util::quote_identifier;

const FIXED_COLUMNS: [&str; 5] = ["id", "title", "body", "created_at", "updated_at"];

pub(super) struct NoteRow {
    pub(super) id: SqlValue,
    pub(super) title: SqlValue,
    pub(super) body: SqlValue,
    pub(super) created_at: SqlValue,
    pub(super) updated_at: SqlValue,
    pub(super) columns: HashMap<PropertyName, SqlValue>,
}

impl NoteRow {
    pub(super) fn read(row: &Row, properties: &[PropertySchema]) -> rusqlite::Result<Self> {
        let columns = {
            let to_column = |property_schema: &PropertySchema| {
                let name = property_schema.name().as_str();
                Ok((property_schema.name().clone(), row.get(name)?))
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

pub(super) fn notes_sql(
    table: &TableName,
    properties: &[PropertySchema],
    id: Option<&NoteId>,
) -> String {
    let fixed = FIXED_COLUMNS.iter().map(|name| quote_identifier(name));
    let columns = column_properties(properties)
        .map(|property_schema| quote_identifier(property_schema.name().as_str()));
    let selected = fixed.chain(columns).collect::<Vec<_>>().join(", ");
    let filter = match id {
        Some(_) => " WHERE \"id\" = :id",
        None => "",
    };
    let table = quote_identifier(table.as_str());
    format!("SELECT {selected} FROM {table}{filter} ORDER BY \"updated_at\" DESC, \"id\"")
}

fn column_properties(properties: &[PropertySchema]) -> impl Iterator<Item = &PropertySchema> {
    properties
        .iter()
        .filter(|property_schema| !property_schema.kind().is_multiple())
}
