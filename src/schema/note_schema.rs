mod property_schema;
mod scalar_type;

pub use property_schema::{Cardinality, PropertyKind, PropertySchema};
pub use scalar_type::ScalarType;

use super::classified_tables::{JunctionTable, NoteTable};
use super::{PropertyName, TableName};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteSchema {
    table: TableName,
    properties: Vec<PropertySchema>,
}

impl NoteSchema {
    pub(super) fn new(note: NoteTable, junctions: &[JunctionTable]) -> Self {
        let properties = {
            let from_junctions = junctions
                .iter()
                .filter(|j| j.is_owned_by(&note.name))
                .map(JunctionTable::to_property_schema);
            let all = note.properties.into_iter().chain(from_junctions);
            // 同じ名前のプロパティが複数あるときは、どれを指すか決まらないため、そのすべてを除く
            without_ambiguous_names(all.collect())
        };
        Self {
            table: note.name,
            properties,
        }
    }

    pub fn table(&self) -> &TableName {
        &self.table
    }

    pub fn properties(&self) -> &[PropertySchema] {
        &self.properties
    }

    pub(crate) fn find_property(&self, name: &PropertyName) -> Option<&PropertySchema> {
        self.properties.iter().find(|p| p.name() == name)
    }

    pub(crate) fn differing_properties<'a>(
        names: impl Iterator<Item = &'a PropertyName>,
        left: &Self,
        right: &Self,
    ) -> Vec<PropertyName> {
        let mut differing: Vec<PropertyName> = names
            .filter(|name| kind_of(left, name) != kind_of(right, name))
            .cloned()
            .collect();
        differing.sort();
        differing
    }
}

fn kind_of<'a>(schema: &'a NoteSchema, name: &PropertyName) -> Option<&'a PropertyKind> {
    schema.find_property(name).map(PropertySchema::kind)
}

fn without_ambiguous_names(properties: Vec<PropertySchema>) -> Vec<PropertySchema> {
    properties
        .iter()
        .filter(|p| properties.iter().filter(|q| q.name() == p.name()).count() == 1)
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::classified_tables::ClassifiedTables;
    use crate::schema::raw_table::test_support::{choice, foreign_key, junction, note, summary};
    use crate::schema::raw_table::{RawTable, RawTables};

    fn build(tables: Vec<RawTable>) -> Vec<NoteSchema> {
        let tables = ClassifiedTables::new(RawTables(tables));
        tables
            .notes
            .into_iter()
            .map(|note| NoteSchema::new(note, &tables.junctions))
            .collect()
    }

    #[test]
    fn junction_properties_come_after_column_properties() {
        let result = build(vec![
            note("task", &["own"], Vec::new()),
            choice("a"),
            choice("b"),
            junction("task_a", "task", ("first", "a")),
            junction("task_b", "task", ("second", "b")),
        ]);
        assert_eq!(
            summary(result[0].properties()),
            [
                "own: Text",
                "first: choice a Multiple(task_a)",
                "second: choice b Multiple(task_b)"
            ]
        );
    }

    #[test]
    fn reference_column_and_junction_with_same_name_are_both_dropped() {
        let result = build(vec![
            note(
                "task",
                &["tag", "keep"],
                vec![foreign_key(0, "tag", "tag", None)],
            ),
            choice("tag"),
            junction("task_tag", "task", ("tag", "tag")),
        ]);
        assert_eq!(summary(result[0].properties()), ["keep: Text"]);
    }

    #[test]
    fn names_that_differ_only_in_ascii_case_are_both_dropped() {
        let result = build(vec![
            note("task", &["Tag", "keep"], Vec::new()),
            choice("tag"),
            junction("task_tag", "task", ("tag", "tag")),
        ]);
        assert_eq!(summary(result[0].properties()), ["keep: Text"]);
    }

    #[test]
    fn names_that_differ_in_non_ascii_case_are_kept() {
        let result = build(vec![
            note("task", &["É"], Vec::new()),
            choice("é"),
            junction("task_e", "task", ("é", "é")),
        ]);
        assert_eq!(
            summary(result[0].properties()),
            ["É: Text", "é: choice é Multiple(task_e)"]
        );
    }

    #[test]
    fn value_column_and_junction_with_same_name_are_both_dropped() {
        let result = build(vec![
            note("task", &["tag", "keep"], Vec::new()),
            choice("tag"),
            junction("task_tag", "task", ("tag", "tag")),
        ]);
        assert_eq!(summary(result[0].properties()), ["keep: Text"]);
    }

    #[test]
    fn same_name_from_two_junctions_is_dropped() {
        let result = build(vec![
            note("task", &["keep"], Vec::new()),
            note("project", &[], Vec::new()),
            junction("task_a", "task", ("main", "project")),
            junction("task_b", "task", ("main", "project")),
        ]);
        assert_eq!(summary(result[0].properties()), ["keep: Text"]);
    }

    fn schema_of(sql: &str) -> NoteSchema {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(sql).unwrap();
        let catalog = crate::schema::Catalog::parse(RawTables::read(&conn).unwrap());
        catalog.find_note_schema("task").unwrap().clone()
    }

    const SCHEMA: &str = "
        CREATE TABLE tag (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
        CREATE TABLE status (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL);
        CREATE TABLE task (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL,
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            due_at TEXT, memo TEXT, score REAL,
            state TEXT REFERENCES status(id));
        CREATE TABLE task_tag (owner TEXT NOT NULL REFERENCES task(id),
            tag TEXT NOT NULL REFERENCES tag(id));";

    fn differing(names: &[&str], altered: &str) -> Vec<String> {
        let names: Vec<PropertyName> = names.iter().map(|n| PropertyName::new(*n)).collect();
        NoteSchema::differing_properties(names.iter(), &schema_of(SCHEMA), &schema_of(altered))
            .iter()
            .map(|name| name.as_str().to_owned())
            .collect()
    }

    #[test]
    fn properties_that_are_not_named_are_not_compared() {
        let altered = SCHEMA
            .replace("memo TEXT,", "memo TEXT, extra TEXT,")
            .replace(", score REAL", "");
        assert!(differing(&["memo", "tag"], &altered).is_empty());
        assert!(differing(&["memo", "tag", "state"], SCHEMA).is_empty());
    }

    #[test]
    fn a_property_that_is_missing_or_has_another_kind_is_reported() {
        let without_memo = SCHEMA.replace("memo TEXT, ", "");
        assert_eq!(differing(&["memo"], &without_memo), ["memo"]);
        let kind_changed = SCHEMA.replace("state TEXT REFERENCES status(id)", "state TEXT");
        assert_eq!(differing(&["state"], &kind_changed), ["state"]);
        let junction_changed = SCHEMA.replace("TABLE task_tag", "TABLE task_tags");
        assert_eq!(differing(&["tag"], &junction_changed), ["tag"]);
    }

    #[test]
    fn every_differing_property_is_reported_in_name_order_every_time() {
        let altered = SCHEMA
            .replace("memo TEXT, ", "")
            .replace("score REAL", "score_at REAL");
        for _ in 0..20 {
            let names = ["score", "memo", "due_at"];
            assert_eq!(differing(&names, &altered), ["memo", "score"]);
        }
    }
}
