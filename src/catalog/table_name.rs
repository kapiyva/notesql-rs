use std::cmp::Ordering;
use std::hash::{Hash, Hasher};

use crate::sql_util::{cmp_identifiers, eq_identifiers, hash_identifier};

#[derive(Debug, Clone)]
pub struct TableName(String);

impl TableName {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl PartialEq for TableName {
    fn eq(&self, other: &Self) -> bool {
        eq_identifiers(&self.0, &other.0)
    }
}

impl Eq for TableName {}

impl Hash for TableName {
    fn hash<H: Hasher>(&self, state: &mut H) {
        hash_identifier(&self.0, state)
    }
}

impl PartialOrd for TableName {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for TableName {
    fn cmp(&self, other: &Self) -> Ordering {
        cmp_identifiers(&self.0, &other.0)
    }
}

impl std::fmt::Display for TableName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn accepts_empty() {
        assert_eq!(TableName::new("").as_str(), "");
    }

    #[test]
    fn equal_ignoring_ascii_case_and_keeps_spelling() {
        let name = TableName::new("Tag");
        assert_eq!(name, TableName::new("tag"));
        assert_eq!(name.as_str(), "Tag");
        assert_eq!(name.to_string(), "Tag");
    }

    #[test]
    fn differs_in_non_ascii_case() {
        assert_ne!(TableName::new("É"), TableName::new("é"));
    }

    #[test]
    fn equal_values_hash_equal() {
        let set: HashSet<TableName> = [
            TableName::new("Tag"),
            TableName::new("TAG"),
            TableName::new("other"),
        ]
        .into();
        assert_eq!(set.len(), 2);
        assert!(set.contains(&TableName::new("tAg")));
    }

    #[test]
    fn ordering_ignores_ascii_case() {
        assert_eq!(
            TableName::new("Tag").cmp(&TableName::new("tag")),
            Ordering::Equal
        );
        assert!(TableName::new("B") > TableName::new("a"));
        assert!(TableName::new("a") < TableName::new("B"));
    }
}
