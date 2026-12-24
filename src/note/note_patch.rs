use std::collections::HashMap;

use super::property::{ClearPropertyError, PropertyValue, SetPropertyError};
use super::property_input::PropertyInput;
use super::{Body, Title};
use crate::catalog::{NoteSchema, PropertyName};

#[derive(Debug, Clone, PartialEq)]
pub struct NotePatch {
    schema: NoteSchema,
    title: Option<Option<Title>>,
    body: Option<Body>,
    properties: HashMap<PropertyName, PropertyValue>,
}

impl NotePatch {
    pub fn new(schema: &NoteSchema) -> Self {
        Self {
            schema: schema.clone(),
            title: None,
            body: None,
            properties: HashMap::new(),
        }
    }

    pub fn title(self, title: &str) -> Self {
        Self {
            title: Some(Some(Title::new(title))),
            ..self
        }
    }

    pub fn clear_title(self) -> Self {
        Self {
            title: Some(None),
            ..self
        }
    }

    pub fn body(self, body: &str) -> Self {
        Self {
            body: Some(Body::new(body)),
            ..self
        }
    }

    /// 文字列はプロパティの種類に合わせて読み、選択とリレーションでは ID として読む。
    /// 同じ名前(大文字と小文字だけの違いも同じ名前)を 2 回指定すると、あとの指定が残る
    pub fn set(
        mut self,
        name: &str,
        input: impl Into<PropertyInput>,
    ) -> Result<Self, SetPropertyError> {
        let name = PropertyName::new(name);
        let property_schema = self
            .schema
            .find_property(&name)
            .ok_or_else(|| SetPropertyError::UnknownProperty(name.clone()))?;
        let value = PropertyValue::from_input(property_schema, input.into())?;
        self.properties.insert(name, value);
        Ok(self)
    }

    pub fn clear(mut self, name: &str) -> Result<Self, ClearPropertyError> {
        let name = PropertyName::new(name);
        let property_schema = self
            .schema
            .find_property(&name)
            .ok_or_else(|| ClearPropertyError::UnknownProperty(name.clone()))?;
        let value = PropertyValue::empty(property_schema.kind());
        self.properties.insert(name, value);
        Ok(self)
    }

    #[cfg_attr(not(test), expect(dead_code))]
    pub(crate) fn schema(&self) -> &NoteSchema {
        &self.schema
    }

    #[cfg_attr(not(test), expect(dead_code))]
    pub(crate) fn title_change(&self) -> Option<Option<&Title>> {
        self.title.as_ref().map(Option::as_ref)
    }

    #[cfg_attr(not(test), expect(dead_code))]
    pub(crate) fn body_change(&self) -> Option<&Body> {
        self.body.as_ref()
    }

    #[cfg_attr(not(test), expect(dead_code))]
    pub(crate) fn properties(&self) -> &HashMap<PropertyName, PropertyValue> {
        &self.properties
    }

    #[cfg_attr(not(test), expect(dead_code))]
    pub(crate) fn is_empty(&self) -> bool {
        self.title.is_none() && self.body.is_none() && self.properties.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{name, schema, text};
    use super::*;
    use crate::choice::ChoiceId;

    fn build() -> NotePatch {
        NotePatch::new(&schema())
    }

    #[test]
    fn a_new_patch_is_empty() {
        assert!(build().is_empty());
    }

    #[test]
    fn any_change_makes_the_patch_not_empty() {
        assert!(!build().title("t").is_empty());
        assert!(!build().clear_title().is_empty());
        assert!(!build().body("").is_empty());
        assert!(!build().set("memo", "x").unwrap().is_empty());
        assert!(!build().clear("memo").unwrap().is_empty());
    }

    #[test]
    fn the_title_change_distinguishes_setting_from_clearing() {
        assert_eq!(build().title_change(), None);
        assert_eq!(build().clear_title().title_change(), Some(None));
        let titled = build().title("t");
        assert_eq!(titled.title_change(), Some(Some(&Title::new("t"))));
        assert_eq!(build().body("b").body_change(), Some(&Body::new("b")));
    }

    #[test]
    fn set_reads_the_input_according_to_the_property() {
        let built = build()
            .set("tag", ["a", "b"])
            .unwrap()
            .set("memo", "x")
            .unwrap();
        assert_eq!(
            built.properties().get(&name("tag")),
            Some(&PropertyValue::Choices(vec![
                ChoiceId::new("a"),
                ChoiceId::new("b")
            ]))
        );
        assert_eq!(built.properties().get(&name("memo")), Some(&text("x")));
    }

    #[test]
    fn set_and_clear_reject_unknown_names() {
        assert_eq!(
            build().set("nothing", "x").unwrap_err(),
            SetPropertyError::UnknownProperty(name("nothing"))
        );
        assert_eq!(
            build().clear("nothing").unwrap_err(),
            ClearPropertyError::UnknownProperty(name("nothing"))
        );
    }

    #[test]
    fn set_rejects_values_that_do_not_fit() {
        assert_eq!(
            build().set("tag", "a").unwrap_err(),
            SetPropertyError::MismatchedValue(name("tag"))
        );
    }

    #[test]
    fn names_are_matched_ignoring_ascii_case() {
        let built = build().set("MEMO", "x").unwrap();
        assert_eq!(built.properties().get(&name("memo")), Some(&text("x")));
        assert_eq!(built.properties().len(), 1);
    }

    #[test]
    fn the_same_name_given_twice_keeps_the_later_one() {
        let built = build()
            .set("memo", "first")
            .unwrap()
            .set("MEMO", "second")
            .unwrap();
        assert_eq!(built.properties().len(), 1);
        assert_eq!(built.properties().get(&name("memo")), Some(&text("second")));
        let cleared = built.clear("memo").unwrap();
        assert_eq!(
            cleared.properties().get(&name("memo")),
            Some(&PropertyValue::Scalar(None))
        );
    }

    #[test]
    fn clear_makes_an_empty_value_of_the_kind() {
        let built = ["memo", "state", "parent", "tag", "related"]
            .into_iter()
            .try_fold(build(), |built, property| built.clear(property))
            .unwrap();
        let expected = [
            ("memo", PropertyValue::Scalar(None)),
            ("state", PropertyValue::Choice(None)),
            ("parent", PropertyValue::Relation(None)),
            ("tag", PropertyValue::Choices(vec![])),
            ("related", PropertyValue::Relations(vec![])),
        ];
        for (property, value) in expected {
            assert_eq!(built.properties().get(&name(property)), Some(&value));
        }
    }

    #[test]
    fn the_schema_is_kept() {
        assert_eq!(build().schema(), &schema());
    }
}
