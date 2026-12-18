use super::raw_table::RawColumn;

/// 列の名前と宣言から決めた目安で、保存されている値の型とは限らない
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ValueType {
    Timestamp,
    Date,
    Text,
    Number,
    Any,
}

impl ValueType {
    pub(super) fn infer(column: &RawColumn) -> Self {
        if column.name.ends_with("_at") {
            return Self::Timestamp;
        }
        if column.name.ends_with("_date") {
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
    use super::super::raw_table::test_support::column;
    use super::*;

    #[test]
    fn infers_from_name_then_declared_type() {
        let cases = [
            ("due_at", "TEXT", ValueType::Timestamp),
            ("due_at", "", ValueType::Timestamp),
            ("entry_date", "INTEGER", ValueType::Date),
            ("x", "INTEGER", ValueType::Number),
            ("x", "bigint", ValueType::Number),
            ("x", "POINT", ValueType::Number),
            ("x", "VARCHAR(10)", ValueType::Text),
            ("x", "nchar", ValueType::Text),
            ("x", "CLOB", ValueType::Text),
            ("x", "text", ValueType::Text),
            ("x", "TINYINT TEXT", ValueType::Number),
            ("x", "BLOB", ValueType::Any),
            ("x", "", ValueType::Any),
            ("x", "ANY", ValueType::Any),
            ("x", "any", ValueType::Any),
            ("x", "REAL", ValueType::Number),
            ("x", "FLOAT", ValueType::Number),
            ("x", "NUMERIC", ValueType::Number),
            ("x", "BOOLEAN", ValueType::Number),
            ("x", "DOUBLE PRECISION", ValueType::Number),
            ("x", "DECIMAL(10,5)", ValueType::Number),
            ("x", "JSON", ValueType::Any),
            ("x", "DATE", ValueType::Any),
            ("x", "DATETIME", ValueType::Any),
            ("x", "UUID", ValueType::Any),
            ("candidate", "TEXT", ValueType::Text),
            ("x_date_y", "TEXT", ValueType::Text),
            ("at", "TEXT", ValueType::Text),
            ("x_at_y", "TEXT", ValueType::Text),
        ];
        for (name, declared, expected) in cases {
            assert_eq!(
                ValueType::infer(&column(name, declared, false, 0)),
                expected,
                "{name} {declared}"
            );
        }
    }
}
