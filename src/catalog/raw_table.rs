use rusqlite::{Connection, Row};
use std::collections::BTreeMap;

use super::{ColumnName, TableName};
use crate::error::InternalSqliteError;

// 読み込まれていないモジュールの仮想テーブルは pragma_table_info がエラーになり、カタログ全体を読めなくする
const USER_TABLES: &str = "SELECT name FROM sqlite_master \
     WHERE type = 'table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' \
     AND sql NOT LIKE 'CREATE VIRTUAL TABLE%'";

#[derive(Debug)]
pub(crate) struct RawTables(pub(super) Vec<RawTable>);

impl RawTables {
    pub(crate) fn read(conn: &Connection) -> Result<Self, InternalSqliteError> {
        let mut foreign_keys_by_table =
            group_by_table(select_foreign_key_rows(conn)?, |row| &row.table);
        let to_table = |(name, rows): (TableName, Vec<ColumnRow>)| {
            let foreign_keys = foreign_keys_by_table.remove(&name).unwrap_or_default();
            RawTable::from_rows(name, rows, &foreign_keys)
        };
        let columns_by_table = group_by_table(select_column_rows(conn)?, |row| &row.table);
        Ok(Self(columns_by_table.into_iter().map(to_table).collect()))
    }
}

#[derive(Debug)]
pub(super) struct RawTable {
    pub(super) name: TableName,
    pub(super) columns: Vec<RawColumn>,
}

impl RawTable {
    fn from_rows(name: TableName, rows: Vec<ColumnRow>, foreign_keys: &[ForeignKeyRow]) -> Self {
        let columns = {
            let to_column = |row: ColumnRow| RawColumn {
                foreign_key_target: find_foreign_key_target(&row.name, foreign_keys),
                name: row.name,
                declared_type: row.declared_type,
                not_null: row.not_null,
                pk_position: row.pk_position,
            };
            rows.into_iter().map(to_column).collect()
        };
        Self { name, columns }
    }
}

#[derive(Debug)]
pub(super) struct RawColumn {
    pub(super) name: ColumnName,
    pub(super) declared_type: String,
    pub(super) not_null: bool,
    pub(super) pk_position: i64,
    pub(super) foreign_key_target: Option<RawForeignKeyTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RawForeignKeyTarget {
    pub(super) table: TableName,
    pub(super) column: Option<ColumnName>,
}

impl RawForeignKeyTarget {
    pub(super) fn is_id_column(&self) -> bool {
        self.column
            .as_ref()
            .is_none_or(|column| *column == ColumnName::new("id"))
    }
}

struct ColumnRow {
    table: TableName,
    name: ColumnName,
    declared_type: String,
    not_null: bool,
    pk_position: i64,
}

impl ColumnRow {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            table: TableName::new(row.get::<_, String>(0)?),
            name: ColumnName::new(row.get::<_, String>(1)?),
            declared_type: row.get(2)?,
            not_null: row.get(3)?,
            pk_position: row.get(4)?,
        })
    }
}

pub(super) struct ForeignKeyRow {
    table: TableName,
    key_id: i64,
    column: ColumnName,
    target: RawForeignKeyTarget,
}

impl ForeignKeyRow {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            table: TableName::new(row.get::<_, String>(0)?),
            key_id: row.get(1)?,
            column: ColumnName::new(row.get::<_, String>(2)?),
            target: RawForeignKeyTarget {
                table: TableName::new(row.get::<_, String>(3)?),
                column: row.get::<_, Option<String>>(4)?.map(ColumnName::new),
            },
        })
    }
}

fn select_column_rows(conn: &Connection) -> Result<Vec<ColumnRow>, InternalSqliteError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT t.name, c.name, c.type, c.\"notnull\", c.pk \
         FROM ({USER_TABLES}) t JOIN pragma_table_info(t.name) c \
         ORDER BY t.name, c.cid"
    ))?;
    let rows = stmt
        .query_map([], ColumnRow::from_row)?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

fn select_foreign_key_rows(conn: &Connection) -> Result<Vec<ForeignKeyRow>, InternalSqliteError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT t.name, f.id, f.\"from\", f.\"table\", f.\"to\" \
         FROM ({USER_TABLES}) t JOIN pragma_foreign_key_list(t.name) f"
    ))?;
    let rows = stmt
        .query_map([], ForeignKeyRow::from_row)?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

fn group_by_table<T>(
    rows: Vec<T>,
    table_of: impl Fn(&T) -> &TableName,
) -> BTreeMap<TableName, Vec<T>> {
    let mut grouped: BTreeMap<TableName, Vec<T>> = BTreeMap::new();
    for row in rows {
        grouped.entry(table_of(&row).clone()).or_default().push(row);
    }
    grouped
}

fn find_foreign_key_target(
    column: &ColumnName,
    rows: &[ForeignKeyRow],
) -> Option<RawForeignKeyTarget> {
    let is_single_column_key =
        |row: &&ForeignKeyRow| rows.iter().filter(|r| r.key_id == row.key_id).count() == 1;
    let mut keys = rows
        .iter()
        .filter(|row| row.column == *column)
        .filter(is_single_column_key);
    match (keys.next(), keys.next()) {
        (Some(key), None) => Some(key.target.clone()),
        // 1 つのカラムに外部キーが複数あると、どれを指すか決まらない
        _ => None,
    }
}

#[cfg(test)]
pub(in crate::catalog) mod test_support {
    use super::{ForeignKeyRow, RawColumn, RawForeignKeyTarget, RawTable, find_foreign_key_target};
    use crate::catalog::{Cardinality, ColumnName, PropertyKind, PropertySchema, TableName};

    pub(in crate::catalog) fn column(
        name: &str,
        declared_type: &str,
        not_null: bool,
        pk_position: i64,
    ) -> RawColumn {
        RawColumn {
            name: ColumnName::new(name),
            declared_type: declared_type.into(),
            not_null,
            pk_position,
            foreign_key_target: None,
        }
    }

    pub(in crate::catalog) fn foreign_key(
        key_id: i64,
        column: &str,
        target_table: &str,
        target_column: Option<&str>,
    ) -> ForeignKeyRow {
        ForeignKeyRow {
            table: TableName::new(""),
            key_id,
            column: ColumnName::new(column),
            target: RawForeignKeyTarget {
                table: TableName::new(target_table),
                column: target_column.map(ColumnName::new),
            },
        }
    }

    pub(in crate::catalog) fn table(
        name: &str,
        mut columns: Vec<RawColumn>,
        foreign_keys: Vec<ForeignKeyRow>,
    ) -> RawTable {
        for column in &mut columns {
            column.foreign_key_target = find_foreign_key_target(&column.name, &foreign_keys);
        }
        RawTable {
            name: TableName::new(name),
            columns,
        }
    }

    pub(in crate::catalog) fn note_columns() -> Vec<RawColumn> {
        vec![
            column("id", "TEXT", true, 1),
            column("title", "TEXT", false, 0),
            column("body", "TEXT", true, 0),
            column("created_at", "TEXT", true, 0),
            column("updated_at", "TEXT", true, 0),
        ]
    }

    pub(in crate::catalog) fn choice_columns() -> Vec<RawColumn> {
        vec![
            column("id", "TEXT", true, 1),
            column("label", "TEXT", true, 0),
        ]
    }

    pub(in crate::catalog) fn note(
        name: &str,
        extra: &[&str],
        foreign_keys: Vec<ForeignKeyRow>,
    ) -> RawTable {
        let mut columns = note_columns();
        columns.extend(extra.iter().map(|c| column(c, "TEXT", false, 0)));
        table(name, columns, foreign_keys)
    }

    pub(in crate::catalog) fn choice(name: &str) -> RawTable {
        table(name, choice_columns(), Vec::new())
    }

    pub(in crate::catalog) fn other_table(
        name: &str,
        columns: &[&str],
        foreign_keys: Vec<ForeignKeyRow>,
    ) -> RawTable {
        let columns = columns
            .iter()
            .map(|c| column(c, "TEXT", false, 0))
            .collect();
        table(name, columns, foreign_keys)
    }

    pub(in crate::catalog) fn junction(name: &str, a: (&str, &str), b: (&str, &str)) -> RawTable {
        other_table(
            name,
            &[a.0, b.0],
            vec![
                foreign_key(0, a.0, a.1, None),
                foreign_key(1, b.0, b.1, None),
            ],
        )
    }

    pub(in crate::catalog) fn summary(properties: &[PropertySchema]) -> Vec<String> {
        properties
            .iter()
            .map(|p| {
                let describe = |cardinality: &Cardinality| match cardinality {
                    Cardinality::Single => "Single".to_owned(),
                    Cardinality::Multiple(owner_column) => {
                        format!(
                            "Multiple({}.{})",
                            owner_column.junction_table(),
                            owner_column.name()
                        )
                    }
                };
                let kind = match p.kind() {
                    PropertyKind::Scalar(v) => format!("{v:?}"),
                    PropertyKind::Choice { table, cardinality } => {
                        format!("choice {table} {}", describe(cardinality))
                    }
                    PropertyKind::Relation { table, cardinality } => {
                        format!("relation {table} {}", describe(cardinality))
                    }
                };
                format!("{}: {kind}", p.name())
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::foreign_key;
    use super::*;

    #[test]
    fn foreign_key_target_is_found_only_for_a_sole_single_column_key() {
        let rows = [
            foreign_key(0, "sole", "a", None),
            foreign_key(1, "twice", "a", None),
            foreign_key(2, "twice", "b", None),
            foreign_key(3, "composite_x", "a", Some("id")),
            foreign_key(3, "composite_y", "a", Some("label")),
        ];
        assert_eq!(
            find_foreign_key_target(&ColumnName::new("sole"), &rows),
            Some(RawForeignKeyTarget {
                table: TableName::new("a"),
                column: None,
            })
        );
        for column in ["twice", "composite_x", "composite_y", "none"] {
            assert_eq!(
                find_foreign_key_target(&ColumnName::new(column), &rows),
                None,
                "{column}"
            );
        }
    }
}
