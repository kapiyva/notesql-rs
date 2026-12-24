use std::collections::HashMap;

use super::property::{ClearPropertyError, PropertyValue, SetPropertyError};
use super::property_input::PropertyInput;
use super::{Body, Title};
use crate::catalog::{NoteSchema, PropertyName};

#[derive(Debug, Clone, PartialEq)]
pub struct NewNote {
    schema: NoteSchema,
    title: Option<Title>,
    body: Body,
    properties: HashMap<PropertyName, PropertyValue>,
}

impl NewNote {
    pub fn new(schema: &NoteSchema, title: Option<&str>, body: &str) -> Self {
        Self {
            schema: schema.clone(),
            title: title.map(Title::new),
            body: Body::new(body),
            properties: HashMap::new(),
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

    /// カラムの値は `DEFAULT` を使わず NULL にし、複数値のプロパティは空にする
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
    pub(crate) fn title(&self) -> Option<&Title> {
        self.title.as_ref()
    }

    #[cfg_attr(not(test), expect(dead_code))]
    pub(crate) fn body(&self) -> &Body {
        &self.body
    }

    #[cfg_attr(not(test), expect(dead_code))]
    pub(crate) fn properties(&self) -> &HashMap<PropertyName, PropertyValue> {
        &self.properties
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{name, schema, text};
    use super::*;
    use crate::choice::ChoiceId;

    fn build() -> NewNote {
        NewNote::new(&schema(), Some("t"), "b")
    }

    #[test]
    fn title_and_body_are_kept() {
        let new = build();
        assert_eq!(new.title(), Some(&Title::new("t")));
        assert_eq!(new.body(), &Body::new("b"));
        assert_eq!(NewNote::new(&schema(), None, "").title(), None);
        assert!(new.properties().is_empty());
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
