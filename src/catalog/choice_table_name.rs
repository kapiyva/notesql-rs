#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ChoiceTableName(String);

impl ChoiceTableName {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ChoiceTableName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_empty() {
        assert_eq!(ChoiceTableName::new("").as_str(), "");
    }
}
