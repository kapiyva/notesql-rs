use rusqlite::Connection;

use super::{
    Cardinality, OwnerColumn, PropertyKind, PropertyName, PropertySchema, ScalarType, TableName,
};
use crate::error::InternalSqliteError;
use crate::sql_util::quote_identifier;

pub(crate) fn name_exists(
    conn: &Connection,
    name: &TableName,
) -> Result<bool, InternalSqliteError> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master \
         WHERE name = ?1 COLLATE NOCASE AND type IN ('table', 'view', 'index'))",
        [name.as_str()],
        |row| row.get(0),
    )?)
}

pub(crate) fn create_note_table(
    conn: &Connection,
    name: &TableName,
) -> Result<(), InternalSqliteError> {
    let sql = format!(
        "CREATE TABLE {} (id TEXT PRIMARY KEY NOT NULL, title TEXT, body TEXT NOT NULL, \
         created_at TEXT NOT NULL, updated_at TEXT NOT NULL)",
        quote_identifier(name.as_str())
    );
    Ok(conn.execute_batch(&sql)?)
}

pub(crate) fn create_choice_table(
    conn: &Connection,
    name: &TableName,
) -> Result<(), InternalSqliteError> {
    let sql = format!(
        "CREATE TABLE {} (id TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL)",
        quote_identifier(name.as_str())
    );
    Ok(conn.execute_batch(&sql)?)
}

pub(crate) fn add_property(
    conn: &Connection,
    table: &TableName,
    property: &PropertySchema,
) -> Result<(), InternalSqliteError> {
    match property.kind() {
        PropertyKind::Scalar(scalar_type) => add_column(
            conn,
            table,
            property.name(),
            scalar_declaration(*scalar_type),
        ),
        PropertyKind::Choice {
            table: target,
            cardinality,
        }
        | PropertyKind::Relation {
            table: target,
            cardinality,
        } => match cardinality {
            Cardinality::Single => {
                let declaration = format!(
                    "TEXT REFERENCES {}(\"id\") ON DELETE SET NULL",
                    quote_identifier(target.as_str())
                );
                add_column(conn, table, property.name(), &declaration)
            }
            Cardinality::Multiple(owner) => {
                create_junction_table(conn, table, owner, property.name(), target)
            }
        },
    }
}

fn scalar_declaration(scalar_type: ScalarType) -> &'static str {
    match scalar_type {
        ScalarType::Number => "NUMERIC",
        _ => "TEXT",
    }
}

fn add_column(
    conn: &Connection,
    table: &TableName,
    column: &PropertyName,
    declaration: &str,
) -> Result<(), InternalSqliteError> {
    let sql = format!(
        "ALTER TABLE {} ADD COLUMN {} {declaration}",
        quote_identifier(table.as_str()),
        quote_identifier(column.as_str())
    );
    Ok(conn.execute_batch(&sql)?)
}

fn create_junction_table(
    conn: &Connection,
    owner_table: &TableName,
    owner: &OwnerColumn,
    other_column: &PropertyName,
    other_table: &TableName,
) -> Result<(), InternalSqliteError> {
    let declaration = |column: &str, target: &TableName| {
        format!(
            "{} TEXT NOT NULL REFERENCES {}(\"id\") ON DELETE CASCADE",
            quote_identifier(column),
            quote_identifier(target.as_str())
        )
    };
    let sql = format!(
        "CREATE TABLE {} ({}, {}, PRIMARY KEY ({}, {}))",
        quote_identifier(owner.junction_table().as_str()),
        declaration(owner.name().as_str(), owner_table),
        declaration(other_column.as_str(), other_table),
        quote_identifier(owner.name().as_str()),
        quote_identifier(other_column.as_str())
    );
    Ok(conn.execute_batch(&sql)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Catalog, NewProperty, NewRelations, RawTables};

    fn table(name: &str) -> TableName {
        TableName::new(name)
    }

    fn read(conn: &Connection) -> Catalog {
        Catalog::parse(RawTables::read(conn).unwrap())
    }

    #[test]
    fn name_exists_looks_at_tables_views_and_indexes_ignoring_ascii_case() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE \"É\" (x); CREATE TABLE T (x); CREATE VIEW V AS SELECT 1; CREATE INDEX I ON T(x);
             CREATE TRIGGER G AFTER INSERT ON T BEGIN SELECT 1; END;",
        )
        .unwrap();
        for name in ["t", "v", "i"] {
            assert!(name_exists(&conn, &table(name)).unwrap(), "{name}");
        }
        assert!(name_exists(&conn, &table("É")).unwrap());
        assert!(!name_exists(&conn, &table("é")).unwrap());
        assert!(!name_exists(&conn, &table("g")).unwrap());
    }

    #[test]
    fn created_tables_are_read_back_as_note_and_choice_tables() {
        let conn = Connection::open_in_memory().unwrap();
        create_note_table(&conn, &table("n")).unwrap();
        create_choice_table(&conn, &table("c")).unwrap();
        let catalog = read(&conn);
        assert!(catalog.find_note_schema("n").is_some());
        assert!(catalog.find_choice_table("c").is_some());
    }

    #[test]
    fn added_property_is_read_back_equal_for_every_kind() {
        let relations = NewProperty::relations(NewRelations {
            property: "rel",
            target_table: "N",
            reverse_property: "back",
        });
        let properties = [
            NewProperty::text("a"),
            NewProperty::number("b"),
            NewProperty::timestamp("c_at"),
            NewProperty::date("d_date"),
            NewProperty::choice("e", "C"),
            NewProperty::choices("f", "C"),
            NewProperty::relation("g", "N"),
            relations,
        ];
        for property in properties {
            let property = property.unwrap();
            let conn = Connection::open_in_memory().unwrap();
            create_note_table(&conn, &table("n")).unwrap();
            create_choice_table(&conn, &table("c")).unwrap();
            let expected = property.to_property_schema(&table("n"));
            add_property(&conn, &table("n"), &expected).unwrap();
            let catalog = read(&conn);
            let stored = catalog.find_note_schema("n").unwrap().properties();
            assert!(stored.contains(&expected), "{property:?}: {stored:?}");
            if let Some(reverse) = property.to_reverse_property_schema(&table("n")) {
                assert!(stored.contains(&reverse), "{property:?}: {stored:?}");
            }
        }
    }
}
