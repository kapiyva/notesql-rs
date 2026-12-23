use std::cmp::Ordering;
use std::hash::{Hash, Hasher};

use crate::sql_util::{cmp_identifiers, eq_identifiers, hash_identifier};

#[derive(Debug, Clone)]
pub struct ColumnName(String);

impl ColumnName {
    pub(crate) fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl PartialEq for ColumnName {
    fn eq(&self, other: &Self) -> bool {
        eq_identifiers(&self.0, &other.0)
    }
}

impl Eq for ColumnName {}

impl Hash for ColumnName {
    fn hash<H: Hasher>(&self, state: &mut H) {
        hash_identifier(&self.0, state)
    }
}

impl PartialOrd for ColumnName {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ColumnName {
    fn cmp(&self, other: &Self) -> Ordering {
        cmp_identifiers(&self.0, &other.0)
    }
}

impl std::fmt::Display for ColumnName {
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
        assert_eq!(ColumnName::new("").as_str(), "");
    }

    #[test]
    fn equal_ignoring_ascii_case_and_keeps_spelling() {
        let name = ColumnName::new("Tag");
        assert_eq!(name, ColumnName::new("tag"));
        assert_eq!(name.as_str(), "Tag");
        assert_eq!(name.to_string(), "Tag");
    }

    #[test]
    fn differs_in_non_ascii_case() {
        assert_ne!(ColumnName::new("É"), ColumnName::new("é"));
    }

    #[test]
    fn equal_values_hash_equal() {
        let set: HashSet<ColumnName> = [
            ColumnName::new("Tag"),
            ColumnName::new("TAG"),
            ColumnName::new("other"),
        ]
        .into();
        assert_eq!(set.len(), 2);
        assert!(set.contains(&ColumnName::new("tAg")));
    }

    #[test]
    fn ordering_ignores_ascii_case() {
        assert_eq!(
            ColumnName::new("Tag").cmp(&ColumnName::new("tag")),
            Ordering::Equal
        );
        assert!(ColumnName::new("B") > ColumnName::new("a"));
        assert!(ColumnName::new("a") < ColumnName::new("B"));
    }
}
