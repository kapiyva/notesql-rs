mod classified_tables;
mod column_shape;
mod junction_table;
mod note_schema;
mod note_table;
mod property_name;
mod property_schema;
mod raw_table;
mod reference_column;
mod table_name;
mod value_type;

pub use note_schema::NoteSchema;
pub use property_name::PropertyName;
pub use property_schema::{Cardinality, PropertyKind, PropertySchema};
pub use table_name::TableName;
pub use value_type::ValueType;

use rusqlite::Connection;

use self::classified_tables::ClassifiedTables;
use self::raw_table::RawTable;
use crate::error::InternalSqliteError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    note_schemas: Vec<NoteSchema>,
    choice_tables: Vec<TableName>,
}

impl Catalog {
    pub(crate) fn read(conn: &Connection) -> Result<Self, InternalSqliteError> {
        let ClassifiedTables {
            notes,
            choices,
            junctions,
        } = ClassifiedTables::new(RawTable::read_all(conn)?);
        Ok(Self {
            note_schemas: notes
                .into_iter()
                .map(|note| NoteSchema::new(note, &junctions))
                .collect(),
            choice_tables: choices,
        })
    }

    pub fn note_schemas(&self) -> &[NoteSchema] {
        &self.note_schemas
    }

    pub fn choice_tables(&self) -> &[TableName] {
        &self.choice_tables
    }

    pub(crate) fn find_choice_table(&self, name: &str) -> Option<&TableName> {
        self.choice_tables
            .iter()
            .find(|table| table.as_str().eq_ignore_ascii_case(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(sql: &str) -> Catalog {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(sql).unwrap();
        Catalog::read(&conn).unwrap()
    }

    #[test]
    fn find_choice_table_ignores_ascii_case_and_returns_catalog_spelling() {
        let catalog = read("CREATE TABLE Todo_Tag (id TEXT PRIMARY KEY, label TEXT NOT NULL)");
        let found = catalog.find_choice_table("TODO_tag");
        assert_eq!(found.map(TableName::as_str), Some("Todo_Tag"));
    }

    #[test]
    fn find_choice_table_skips_note_and_unknown_tables() {
        let catalog = read(
            "CREATE TABLE n (id TEXT PRIMARY KEY, title TEXT, body TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
             CREATE TABLE c (id TEXT PRIMARY KEY, label TEXT NOT NULL)",
        );
        assert_eq!(catalog.find_choice_table("n"), None);
        assert_eq!(catalog.find_choice_table("missing"), None);
    }
}
