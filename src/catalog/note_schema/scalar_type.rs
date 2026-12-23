use crate::catalog::raw_table::RawColumn;

/// 列の名前と宣言から決めた目安で、保存されている値の型とは限らない
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScalarType {
    Timestamp,
    Date,
    Text,
    Number,
    Any,
}

impl ScalarType {
    pub(in crate::catalog) fn infer(column: &RawColumn) -> Self {
        let name = column.name.as_str().to_ascii_lowercase();
        if name.ends_with("_at") {
            return Self::Timestamp;
        }
        if name.ends_with("_date") {
            return Self::Date;
        }
        let declared = column.declared_type.to_ascii_uppercase();
        let contains_any = |names: &[&str]| names.iter().any(|name| declared.contains(name));
        if contains_any(&["INT"]) {
            Self::Number
        } else if contains_any(&["CHAR", "CLOB", "TEXT"]) {
            Self::Text
        } else if contains_any(&["REAL", "FLOA", "DOUB", "NUMERIC", "DECIMAL", "BOOL"]) {
            Self::Number
        } else {
            Self::Any
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::raw_table::test_support::column;

    #[test]
    fn infers_from_name_then_declared_type() {
        let cases = [
            ("due_at", "TEXT", ScalarType::Timestamp),
            ("due_at", "", ScalarType::Timestamp),
            ("entry_date", "INTEGER", ScalarType::Date),
            ("Due_AT", "TEXT", ScalarType::Timestamp),
            ("Entry_Date", "", ScalarType::Date),
            ("x", "INTEGER", ScalarType::Number),
            ("x", "bigint", ScalarType::Number),
            ("x", "POINT", ScalarType::Number),
            ("x", "VARCHAR(10)", ScalarType::Text),
            ("x", "nchar", ScalarType::Text),
            ("x", "CLOB", ScalarType::Text),
            ("x", "text", ScalarType::Text),
            ("x", "TINYINT TEXT", ScalarType::Number),
            ("x", "BLOB", ScalarType::Any),
            ("x", "", ScalarType::Any),
            ("x", "ANY", ScalarType::Any),
            ("x", "any", ScalarType::Any),
            ("x", "REAL", ScalarType::Number),
            ("x", "FLOAT", ScalarType::Number),
            ("x", "NUMERIC", ScalarType::Number),
            ("x", "BOOLEAN", ScalarType::Number),
            ("x", "DOUBLE PRECISION", ScalarType::Number),
            ("x", "DECIMAL(10,5)", ScalarType::Number),
            ("x", "JSON", ScalarType::Any),
            ("x", "DATE", ScalarType::Any),
            ("x", "DATETIME", ScalarType::Any),
            ("x", "UUID", ScalarType::Any),
            ("candidate", "TEXT", ScalarType::Text),
            ("x_date_y", "TEXT", ScalarType::Text),
            ("at", "TEXT", ScalarType::Text),
            ("x_at_y", "TEXT", ScalarType::Text),
        ];
        for (name, declared, expected) in cases {
            assert_eq!(
                ScalarType::infer(&column(name, declared, false, 0)),
                expected,
                "{name} {declared}"
            );
        }
    }
}
