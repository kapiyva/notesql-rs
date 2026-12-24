use super::property::PropertyValue;

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum PropertyInput {
    Text(String),
    Texts(Vec<String>),
    Value(PropertyValue),
}

impl From<&str> for PropertyInput {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for PropertyInput {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<Vec<&str>> for PropertyInput {
    fn from(values: Vec<&str>) -> Self {
        Self::Texts(values.into_iter().map(str::to_owned).collect())
    }
}

impl From<Vec<String>> for PropertyInput {
    fn from(values: Vec<String>) -> Self {
        Self::Texts(values)
    }
}

impl<const N: usize> From<[&str; N]> for PropertyInput {
    fn from(values: [&str; N]) -> Self {
        Self::Texts(values.into_iter().map(str::to_owned).collect())
    }
}

impl<const N: usize> From<[String; N]> for PropertyInput {
    fn from(values: [String; N]) -> Self {
        Self::Texts(values.into())
    }
}

impl From<PropertyValue> for PropertyInput {
    fn from(value: PropertyValue) -> Self {
        Self::Value(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_become_text_and_lists_become_texts() {
        assert_eq!(PropertyInput::from("a"), PropertyInput::Text("a".into()));
        assert_eq!(
            PropertyInput::from("a".to_owned()),
            PropertyInput::Text("a".into())
        );
        let texts = PropertyInput::Texts(vec!["a".into(), "b".into()]);
        assert_eq!(PropertyInput::from(vec!["a", "b"]), texts);
        assert_eq!(
            PropertyInput::from(vec!["a".to_owned(), "b".to_owned()]),
            texts
        );
        assert_eq!(PropertyInput::from(["a", "b"]), texts);
        assert_eq!(PropertyInput::from(["a".to_owned(), "b".to_owned()]), texts);
    }

    #[test]
    fn a_property_value_is_kept_as_it_is() {
        let value = PropertyValue::Choice(None);
        assert_eq!(
            PropertyInput::from(value.clone()),
            PropertyInput::Value(value)
        );
    }
}
