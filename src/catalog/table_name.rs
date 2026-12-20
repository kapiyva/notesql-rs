#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TableName(String);

impl TableName {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn quoted(&self) -> String {
        format!("\"{}\"", self.0.replace('"', "\"\""))
    }
}

impl std::fmt::Display for TableName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_wraps_in_double_quotes() {
        assert_eq!(TableName::new("todo_tag").quoted(), "\"todo_tag\"");
    }

    #[test]
    fn quoted_doubles_inner_quotes() {
        assert_eq!(
            TableName::new("we\"ird order").quoted(),
            "\"we\"\"ird order\""
        );
    }

    #[test]
    fn accepts_empty() {
        assert_eq!(TableName::new("").as_str(), "");
    }
}
