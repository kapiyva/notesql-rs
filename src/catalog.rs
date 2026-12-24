pub(crate) mod table;

mod classified_tables;
mod name;
mod new_property;
mod note_schema;
mod raw_table;

pub use name::{ColumnName, PropertyName, TableName};
pub use new_property::{NewProperty, NewPropertyError, NewRelations};
pub use note_schema::{
    Cardinality, NoteSchema, OwnerColumn, PropertyKind, PropertySchema, ScalarType,
};
pub(crate) use raw_table::RawTables;

use self::classified_tables::ClassifiedTables;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    note_schemas: Vec<NoteSchema>,
    choice_tables: Vec<TableName>,
}

impl Catalog {
    pub(crate) fn parse(tables: RawTables) -> Self {
        let ClassifiedTables {
            notes,
            choices,
            junctions,
        } = ClassifiedTables::new(tables);
        Self {
            note_schemas: notes
                .into_iter()
                .map(|note| NoteSchema::new(note, &junctions))
                .collect(),
            choice_tables: choices,
        }
    }

    pub fn note_schemas(&self) -> &[NoteSchema] {
        &self.note_schemas
    }

    pub fn choice_tables(&self) -> &[TableName] {
        &self.choice_tables
    }

    pub fn find_note_schema(&self, name: &str) -> Option<&NoteSchema> {
        let name = TableName::new(name);
        self.note_schemas
            .iter()
            .find(|schema| schema.table() == &name)
    }

    pub(crate) fn find_choice_table(&self, name: &str) -> Option<&TableName> {
        let name = TableName::new(name);
        self.choice_tables.iter().find(|table| *table == &name)
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::*;

    fn read(sql: &str) -> Catalog {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(sql).unwrap();
        Catalog::parse(RawTables::read(&conn).unwrap())
    }

    #[test]
    fn find_choice_table_ignores_ascii_case_and_returns_catalog_spelling() {
        let catalog =
            read("CREATE TABLE Todo_Tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL)");
        let found = catalog.find_choice_table("TODO_tag");
        assert_eq!(found.map(TableName::as_str), Some("Todo_Tag"));
    }

    #[test]
    fn find_note_schema_ignores_ascii_case_and_returns_catalog_spelling() {
        let catalog = read(
            "CREATE TABLE Todo_Task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL)",
        );
        let found = catalog.find_note_schema("TODO_task");
        assert_eq!(found.map(|s| s.table().as_str()), Some("Todo_Task"));
    }

    #[test]
    fn find_note_schema_skips_choice_and_unknown_tables() {
        let catalog = read("CREATE TABLE c (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL)");
        assert_eq!(catalog.find_note_schema("c"), None);
        assert_eq!(catalog.find_note_schema("missing"), None);
    }

    #[test]
    fn find_choice_table_skips_note_and_unknown_tables() {
        let catalog = read(
            "CREATE TABLE n (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
             CREATE TABLE c (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL)",
        );
        assert_eq!(catalog.find_choice_table("n"), None);
        assert_eq!(catalog.find_choice_table("missing"), None);
    }
}
