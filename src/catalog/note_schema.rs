use super::junction_table::JunctionTable;
use super::note_table::NoteTable;
use super::{PropertySchema, TableName};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteSchema {
    table: TableName,
    properties: Vec<PropertySchema>,
}

impl NoteSchema {
    pub(super) fn new(note: NoteTable, junctions: &[JunctionTable]) -> Self {
        let properties = {
            let from_junctions = junctions.iter().flat_map(|j| j.properties_of(&note.name));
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
}

fn without_ambiguous_names(properties: Vec<PropertySchema>) -> Vec<PropertySchema> {
    properties
        .iter()
        .filter(|p| {
            properties
                .iter()
                .filter(|q| q.name().as_str().eq_ignore_ascii_case(p.name().as_str()))
                .count()
                == 1
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::classified_tables::ClassifiedTables;
    use super::super::raw_table::test_support::{choice, foreign_key, junction, note, summary};
    use super::super::raw_table::{RawTable, RawTables};
    use super::*;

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
            junction("task_a", ("task", "task"), ("first", "a")),
            junction("task_b", ("task", "task"), ("second", "b")),
        ]);
        assert_eq!(
            summary(result[0].properties()),
            [
                "own: Text",
                "first: choice a Multiple(task_a.task)",
                "second: choice b Multiple(task_b.task)"
            ]
        );
    }

    #[test]
    fn junction_gives_property_to_each_note_side() {
        let result = build(vec![
            note("project", &[], Vec::new()),
            note("task", &[], Vec::new()),
            junction("task_project", ("task", "task"), ("project", "project")),
        ]);
        assert_eq!(
            summary(result[0].properties()),
            ["task: relation task Multiple(task_project.project)"]
        );
        assert_eq!(
            summary(result[1].properties()),
            ["project: relation project Multiple(task_project.task)"]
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
            junction("task_tag", ("task", "task"), ("tag", "tag")),
        ]);
        assert_eq!(summary(result[0].properties()), ["keep: Text"]);
    }

    #[test]
    fn names_that_differ_only_in_ascii_case_are_both_dropped() {
        let result = build(vec![
            note("task", &["Tag", "keep"], Vec::new()),
            choice("tag"),
            junction("task_tag", ("task", "task"), ("tag", "tag")),
        ]);
        assert_eq!(summary(result[0].properties()), ["keep: Text"]);
    }

    #[test]
    fn names_that_differ_in_non_ascii_case_are_kept() {
        let result = build(vec![
            note("task", &["É"], Vec::new()),
            choice("é"),
            junction("task_e", ("task", "task"), ("é", "é")),
        ]);
        assert_eq!(
            summary(result[0].properties()),
            ["É: Text", "é: choice é Multiple(task_e.task)"]
        );
    }

    #[test]
    fn value_column_and_junction_with_same_name_are_both_dropped() {
        let result = build(vec![
            note("task", &["tag", "keep"], Vec::new()),
            choice("tag"),
            junction("task_tag", ("task", "task"), ("tag", "tag")),
        ]);
        assert_eq!(summary(result[0].properties()), ["keep: Text"]);
    }

    #[test]
    fn same_name_from_two_junctions_is_dropped() {
        let result = build(vec![
            note("project", &["keep"], Vec::new()),
            note("task", &[], Vec::new()),
            junction("task_main", ("task", "task"), ("main", "project")),
            junction("task_sub", ("task", "task"), ("sub", "project")),
        ]);
        assert_eq!(summary(result[0].properties()), ["keep: Text"]);
        assert_eq!(
            summary(result[1].properties()),
            [
                "main: relation project Multiple(task_main.task)",
                "sub: relation project Multiple(task_sub.task)"
            ]
        );
    }
}
