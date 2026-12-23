use std::cmp::Ordering;
use std::hash::{Hash, Hasher};

use crate::sql_util::{cmp_identifiers, eq_identifiers, hash_identifier};

#[derive(Debug, Clone)]
pub struct PropertyName(String);

impl PropertyName {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl PartialEq for PropertyName {
    fn eq(&self, other: &Self) -> bool {
        eq_identifiers(&self.0, &other.0)
    }
}

impl Eq for PropertyName {}

impl Hash for PropertyName {
    fn hash<H: Hasher>(&self, state: &mut H) {
        hash_identifier(&self.0, state)
    }
}

impl PartialOrd for PropertyName {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for PropertyName {
    fn cmp(&self, other: &Self) -> Ordering {
        cmp_identifiers(&self.0, &other.0)
    }
}

impl std::fmt::Display for PropertyName {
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
        assert_eq!(PropertyName::new("").as_str(), "");
    }

    #[test]
    fn equal_ignoring_ascii_case_and_keeps_spelling() {
        let name = PropertyName::new("Tag");
        assert_eq!(name, PropertyName::new("tag"));
        assert_eq!(name.as_str(), "Tag");
        assert_eq!(name.to_string(), "Tag");
    }

    #[test]
    fn differs_in_non_ascii_case() {
        assert_ne!(PropertyName::new("É"), PropertyName::new("é"));
    }

    #[test]
    fn equal_values_hash_equal() {
        let set: HashSet<PropertyName> = [
            PropertyName::new("Tag"),
            PropertyName::new("TAG"),
            PropertyName::new("other"),
        ]
        .into();
        assert_eq!(set.len(), 2);
        assert!(set.contains(&PropertyName::new("tAg")));
    }

    #[test]
    fn ordering_ignores_ascii_case() {
        assert_eq!(
            PropertyName::new("Tag").cmp(&PropertyName::new("tag")),
            Ordering::Equal
        );
        assert!(PropertyName::new("B") > PropertyName::new("a"));
        assert!(PropertyName::new("a") < PropertyName::new("B"));
    }
}
