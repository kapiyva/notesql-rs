use rusqlite::types::Value as SqlValue;
use std::collections::HashSet;

use super::NoteId;
use super::property_input::PropertyInput;
use crate::catalog::{Cardinality, PropertyKind, PropertyName, PropertySchema, ScalarType};
use crate::choice::ChoiceId;
use crate::scalar::{Date, FormattedText, Number, Timestamp};

#[derive(Debug, Clone, PartialEq)]
pub struct Property {
    name: PropertyName,
    value: PropertyValue,
}

impl Property {
    pub(super) fn new(name: PropertyName, value: PropertyValue) -> Self {
        Self { name, value }
    }

    pub fn name(&self) -> &PropertyName {
        &self.name
    }

    pub fn value(&self) -> &PropertyValue {
        &self.value
    }
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum PropertyValue {
    Scalar(Option<Scalar>),
    Choice(Option<ChoiceId>),
    Choices(Vec<ChoiceId>),
    Relation(Option<NoteId>),
    Relations(Vec<NoteId>),
}

impl PropertyValue {
    pub(super) fn parse(
        kind: &PropertyKind,
        column: impl FnOnce() -> SqlValue,
        junction_ids: impl FnOnce() -> Vec<String>,
    ) -> Self {
        match kind {
            PropertyKind::Scalar(scalar_type) => {
                Self::Scalar(Scalar::from_stored(*scalar_type, column()))
            }
            PropertyKind::Choice {
                cardinality: Cardinality::Single,
                ..
            } => Self::Choice(reference_id(column()).map(ChoiceId::new)),
            PropertyKind::Choice {
                cardinality: Cardinality::Multiple(_),
                ..
            } => Self::Choices(junction_ids().into_iter().map(ChoiceId::new).collect()),
            PropertyKind::Relation {
                cardinality: Cardinality::Single,
                ..
            } => Self::Relation(reference_id(column()).map(NoteId::new)),
            PropertyKind::Relation {
                cardinality: Cardinality::Multiple(_),
                ..
            } => Self::Relations(junction_ids().into_iter().map(NoteId::new).collect()),
        }
    }

    pub(super) fn from_input(
        property_schema: &PropertySchema,
        input: PropertyInput,
    ) -> Result<Self, SetPropertyError> {
        let (kind, name) = (property_schema.kind(), property_schema.name());
        let mismatched = || SetPropertyError::MismatchedValue(name.clone());
        let value = match input {
            PropertyInput::Text(_) if kind.owner_column().is_some() => return Err(mismatched()),
            PropertyInput::Text(text) => Self::from_text(kind, text)
                .ok_or_else(|| SetPropertyError::InvalidText(name.clone()))?,
            PropertyInput::Texts(ids) => Self::from_ids(kind, ids).ok_or_else(mismatched)?,
            PropertyInput::Value(value) if value.fits(kind) => value,
            PropertyInput::Value(_) => return Err(mismatched()),
        };
        match value.has_duplicate_ids() {
            true => Err(SetPropertyError::DuplicateValue(name.clone())),
            false => Ok(value),
        }
    }

    pub(super) fn empty(kind: &PropertyKind) -> Self {
        match kind {
            PropertyKind::Scalar(_) => Self::Scalar(None),
            PropertyKind::Choice {
                cardinality: Cardinality::Single,
                ..
            } => Self::Choice(None),
            PropertyKind::Choice { .. } => Self::Choices(Vec::new()),
            PropertyKind::Relation {
                cardinality: Cardinality::Single,
                ..
            } => Self::Relation(None),
            PropertyKind::Relation { .. } => Self::Relations(Vec::new()),
        }
    }

    #[cfg_attr(not(test), expect(dead_code))]
    pub(crate) fn to_column_value(&self) -> Option<SqlValue> {
        let optional_text = |id: Option<&str>| id.map_or(SqlValue::Null, text_value);
        match self {
            Self::Scalar(scalar) => Some(scalar.as_ref().map_or(SqlValue::Null, Scalar::to_sql)),
            Self::Choice(id) => Some(optional_text(id.as_ref().map(ChoiceId::as_str))),
            Self::Relation(id) => Some(optional_text(id.as_ref().map(NoteId::as_str))),
            Self::Choices(_) | Self::Relations(_) => None,
        }
    }

    pub(crate) fn target_ids(&self) -> Option<Vec<&str>> {
        match self {
            Self::Choices(ids) => Some(ids.iter().map(ChoiceId::as_str).collect()),
            Self::Relations(ids) => Some(ids.iter().map(NoteId::as_str).collect()),
            _ => None,
        }
    }

    fn from_text(kind: &PropertyKind, text: String) -> Option<Self> {
        match kind {
            PropertyKind::Scalar(scalar_type) => {
                Scalar::from_text(*scalar_type, text).map(|scalar| Self::Scalar(Some(scalar)))
            }
            PropertyKind::Choice {
                cardinality: Cardinality::Single,
                ..
            } => Some(Self::Choice(Some(ChoiceId::new(text)))),
            PropertyKind::Relation {
                cardinality: Cardinality::Single,
                ..
            } => Some(Self::Relation(Some(NoteId::new(text)))),
            _ => None,
        }
    }

    fn from_ids(kind: &PropertyKind, ids: Vec<String>) -> Option<Self> {
        match kind {
            PropertyKind::Choice {
                cardinality: Cardinality::Multiple(_),
                ..
            } => Some(Self::Choices(ids.into_iter().map(ChoiceId::new).collect())),
            PropertyKind::Relation {
                cardinality: Cardinality::Multiple(_),
                ..
            } => Some(Self::Relations(ids.into_iter().map(NoteId::new).collect())),
            _ => None,
        }
    }

    fn fits(&self, kind: &PropertyKind) -> bool {
        match (kind, self) {
            (PropertyKind::Scalar(scalar_type), Self::Scalar(scalar)) => scalar
                .as_ref()
                .is_none_or(|scalar| scalar.fits(*scalar_type)),
            (
                PropertyKind::Choice {
                    cardinality: Cardinality::Single,
                    ..
                },
                Self::Choice(_),
            )
            | (
                PropertyKind::Relation {
                    cardinality: Cardinality::Single,
                    ..
                },
                Self::Relation(_),
            )
            | (
                PropertyKind::Choice {
                    cardinality: Cardinality::Multiple(_),
                    ..
                },
                Self::Choices(_),
            )
            | (
                PropertyKind::Relation {
                    cardinality: Cardinality::Multiple(_),
                    ..
                },
                Self::Relations(_),
            ) => true,
            _ => false,
        }
    }

    fn has_duplicate_ids(&self) -> bool {
        let is_duplicated = |ids: Vec<&str>| {
            let mut seen = HashSet::new();
            !ids.into_iter().all(|id| seen.insert(id))
        };
        self.target_ids().is_some_and(is_duplicated)
    }
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Scalar {
    Timestamp(FormattedText<Timestamp>),
    Date(FormattedText<Date>),
    Text(String),
    Number(Number),
    Blob(Vec<u8>),
}

impl Scalar {
    fn from_stored(scalar_type: ScalarType, stored: SqlValue) -> Option<Self> {
        match scalar_type {
            ScalarType::Timestamp => formatted_text(stored, Timestamp::new).map(Self::Timestamp),
            ScalarType::Date => formatted_text(stored, Date::new).map(Self::Date),
            _ => Self::from_storage_class(stored),
        }
    }

    fn from_text(scalar_type: ScalarType, text: String) -> Option<Self> {
        match scalar_type {
            ScalarType::Timestamp => Timestamp::new(text)
                .ok()
                .map(|value| Self::Timestamp(FormattedText::Valid(value))),
            ScalarType::Date => Date::new(text)
                .ok()
                .map(|value| Self::Date(FormattedText::Valid(value))),
            ScalarType::Number => number_from_text(&text).map(Self::Number),
            _ => Some(Self::Text(text)),
        }
    }

    fn fits(&self, scalar_type: ScalarType) -> bool {
        matches!(
            (scalar_type, self),
            (
                ScalarType::Timestamp | ScalarType::Any,
                Self::Timestamp(FormattedText::Valid(_))
            ) | (
                ScalarType::Date | ScalarType::Any,
                Self::Date(FormattedText::Valid(_))
            ) | (ScalarType::Text | ScalarType::Any, Self::Text(_))
                | (ScalarType::Number | ScalarType::Any, Self::Number(_))
                | (ScalarType::Any, Self::Blob(_))
        )
    }

    #[cfg_attr(not(test), expect(dead_code))]
    fn to_sql(&self) -> SqlValue {
        match self {
            Self::Timestamp(FormattedText::Valid(value)) => text_value(value.as_str()),
            Self::Date(FormattedText::Valid(value)) => text_value(value.as_str()),
            Self::Timestamp(FormattedText::Malformed { raw })
            | Self::Date(FormattedText::Malformed { raw }) => text_value(raw),
            Self::Text(value) => text_value(value),
            Self::Number(value) => value
                .as_integer()
                .map(SqlValue::Integer)
                .or_else(|| value.as_real().map(SqlValue::Real))
                .unwrap_or(SqlValue::Null),
            Self::Blob(value) => SqlValue::Blob(value.clone()),
        }
    }

    fn from_storage_class(stored: SqlValue) -> Option<Self> {
        match stored {
            SqlValue::Null => None,
            SqlValue::Integer(value) => Some(Self::Number(Number::integer(value))),
            // SQLite は NaN を NULL として保存するので、NaN の REAL は読み出されない
            SqlValue::Real(value) => Number::real(value).ok().map(Self::Number),
            SqlValue::Text(value) => Some(Self::Text(value)),
            SqlValue::Blob(value) => Some(Self::Blob(value)),
        }
    }
}

pub(super) fn formatted_text<T, E>(
    stored: SqlValue,
    parse: impl FnOnce(String) -> Result<T, E>,
) -> Option<FormattedText<T>> {
    text_of(stored).map(|text| FormattedText::parse(text, parse))
}

pub(super) fn text_of(stored: SqlValue) -> Option<String> {
    match stored {
        SqlValue::Null => None,
        SqlValue::Text(text) => Some(text),
        SqlValue::Integer(value) => Some(value.to_string()),
        SqlValue::Real(value) => Some(value.to_string()),
        SqlValue::Blob(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
    }
}

fn number_from_text(text: &str) -> Option<Number> {
    if let Ok(integer) = text.parse::<i64>() {
        return Some(Number::integer(integer));
    }
    let real = text.parse::<f64>().ok().filter(|value| value.is_finite())?;
    Number::real(real).ok()
}

#[cfg_attr(not(test), expect(dead_code))]
fn text_value(text: &str) -> SqlValue {
    SqlValue::Text(text.to_owned())
}

fn reference_id(stored: SqlValue) -> Option<String> {
    match stored {
        SqlValue::Text(id) => Some(id),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SetPropertyError {
    #[error("unknown property {0}")]
    UnknownProperty(PropertyName),
    #[error("the value does not match the kind of property {0}")]
    MismatchedValue(PropertyName),
    #[error("the text cannot be read as a value of property {0}")]
    InvalidText(PropertyName),
    #[error("property {0} has the same id twice")]
    DuplicateValue(PropertyName),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ClearPropertyError {
    #[error("unknown property {0}")]
    UnknownProperty(PropertyName),
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{name, schema};
    use super::*;
    use crate::catalog::{ColumnName, OwnerColumn, TableName};

    fn text(value: &str) -> SqlValue {
        SqlValue::Text(value.to_owned())
    }

    fn timestamp(value: &str) -> Scalar {
        Scalar::Timestamp(FormattedText::Valid(Timestamp::new(value).unwrap()))
    }

    fn malformed<T>(raw: &str) -> FormattedText<T> {
        FormattedText::Malformed {
            raw: raw.to_owned(),
        }
    }

    fn column(scalar_type: ScalarType, stored: SqlValue) -> Option<Scalar> {
        let kind = PropertyKind::Scalar(scalar_type);
        match PropertyValue::parse(&kind, || stored, || unreachable!()) {
            PropertyValue::Scalar(scalar) => scalar,
            other => panic!("unexpected {other:?}"),
        }
    }

    fn choice(cardinality: Cardinality) -> PropertyKind {
        let table = TableName::new("tag");
        PropertyKind::Choice { table, cardinality }
    }

    fn relation(cardinality: Cardinality) -> PropertyKind {
        let table = TableName::new("project");
        PropertyKind::Relation { table, cardinality }
    }

    fn multiple() -> Cardinality {
        Cardinality::Multiple(OwnerColumn::new(
            TableName::new("task_tag"),
            ColumnName::new("task"),
        ))
    }

    fn single(kind: &PropertyKind, stored: SqlValue) -> PropertyValue {
        PropertyValue::parse(kind, || stored, || unreachable!())
    }

    #[test]
    fn timestamp_column_reads_text_in_the_form_as_valid() {
        let stored = text("2026-12-09T09:30:00Z");
        let expected = Some(timestamp("2026-12-09T09:30:00Z"));
        assert_eq!(column(ScalarType::Timestamp, stored), expected);
    }

    #[test]
    fn timestamp_column_keeps_other_text_as_malformed() {
        let stored = text("2026-12-09 09:30:00");
        let expected = Scalar::Timestamp(malformed("2026-12-09 09:30:00"));
        assert_eq!(column(ScalarType::Timestamp, stored), Some(expected));
    }

    #[test]
    fn timestamp_column_keeps_numbers_as_malformed_text() {
        let expected = |raw: &str| Some(Scalar::Timestamp(malformed(raw)));
        assert_eq!(
            column(ScalarType::Timestamp, SqlValue::Integer(1_700_000_000)),
            expected("1700000000")
        );
        assert_eq!(
            column(ScalarType::Timestamp, SqlValue::Real(1.5)),
            expected("1.5")
        );
    }

    #[test]
    fn timestamp_column_reads_null_as_none() {
        assert_eq!(column(ScalarType::Timestamp, SqlValue::Null), None);
    }

    #[test]
    fn timestamp_column_reads_a_blob_as_lossy_utf8_text() {
        let valid = SqlValue::Blob(b"2026-12-09T09:30:00Z".to_vec());
        assert_eq!(
            column(ScalarType::Timestamp, valid),
            Some(timestamp("2026-12-09T09:30:00Z"))
        );
        let invalid = SqlValue::Blob(vec![b'a', 0xff]);
        assert_eq!(
            column(ScalarType::Timestamp, invalid),
            Some(Scalar::Timestamp(malformed("a\u{fffd}")))
        );
    }

    #[test]
    fn date_column_reads_like_a_timestamp_column() {
        let valid = Scalar::Date(FormattedText::Valid(Date::new("2026-12-09").unwrap()));
        assert_eq!(column(ScalarType::Date, text("2026-12-09")), Some(valid));
        assert_eq!(
            column(ScalarType::Date, SqlValue::Integer(20261209)),
            Some(Scalar::Date(malformed("20261209")))
        );
        assert_eq!(column(ScalarType::Date, SqlValue::Null), None);
        assert_eq!(
            column(ScalarType::Date, SqlValue::Blob(b"x".to_vec())),
            Some(Scalar::Date(malformed("x")))
        );
    }

    #[test]
    fn other_columns_follow_the_storage_class() {
        for scalar_type in [ScalarType::Text, ScalarType::Number, ScalarType::Any] {
            assert_eq!(column(scalar_type, SqlValue::Null), None);
            assert_eq!(
                column(scalar_type, SqlValue::Integer(3)),
                Some(Scalar::Number(Number::integer(3)))
            );
            assert_eq!(
                column(scalar_type, SqlValue::Real(1.5)),
                Some(Scalar::Number(Number::real(1.5).unwrap()))
            );
            assert_eq!(
                column(scalar_type, text("2026-12-09")),
                Some(Scalar::Text("2026-12-09".into()))
            );
            assert_eq!(
                column(scalar_type, SqlValue::Blob(vec![1, 2])),
                Some(Scalar::Blob(vec![1, 2]))
            );
        }
    }

    #[test]
    fn nan_is_read_as_none() {
        assert_eq!(column(ScalarType::Any, SqlValue::Real(f64::NAN)), None);
    }

    #[test]
    fn single_reference_reads_null_as_none_and_text_as_id() {
        let choice = choice(Cardinality::Single);
        let relation = relation(Cardinality::Single);
        assert_eq!(single(&choice, SqlValue::Null), PropertyValue::Choice(None));
        assert_eq!(
            single(&choice, text("open")),
            PropertyValue::Choice(Some(ChoiceId::new("open")))
        );
        assert_eq!(
            single(&relation, text("n1")),
            PropertyValue::Relation(Some(NoteId::new("n1")))
        );
    }

    #[test]
    fn single_reference_reads_other_storage_classes_as_none() {
        let choice = choice(Cardinality::Single);
        let relation = relation(Cardinality::Single);
        for stored in [
            SqlValue::Integer(1),
            SqlValue::Real(1.5),
            SqlValue::Blob(vec![1]),
        ] {
            assert_eq!(single(&choice, stored.clone()), PropertyValue::Choice(None));
            assert_eq!(single(&relation, stored), PropertyValue::Relation(None));
        }
    }

    #[test]
    fn text_of_reads_numbers_and_blobs_as_text() {
        assert_eq!(text_of(SqlValue::Null), None);
        assert_eq!(text_of(SqlValue::Integer(7)), Some("7".to_owned()));
        assert_eq!(text_of(SqlValue::Real(1.5)), Some("1.5".to_owned()));
        assert_eq!(
            text_of(SqlValue::Blob(b"ok".to_vec())),
            Some("ok".to_owned())
        );
        assert_eq!(
            text_of(SqlValue::Blob(vec![0xff, b'a'])),
            Some("\u{fffd}a".to_owned())
        );
    }

    #[test]
    fn junction_ids_become_choices_or_relations_in_order() {
        let ids = || vec!["b".to_owned(), "a".to_owned()];
        let parse = |kind: &PropertyKind| PropertyValue::parse(kind, || unreachable!(), ids);
        assert_eq!(
            parse(&choice(multiple())),
            PropertyValue::Choices(vec![ChoiceId::new("b"), ChoiceId::new("a")])
        );
        assert_eq!(
            parse(&relation(multiple())),
            PropertyValue::Relations(vec![NoteId::new("b"), NoteId::new("a")])
        );
    }

    fn property_of(name: &str) -> PropertySchema {
        schema()
            .find_property(&PropertyName::new(name))
            .unwrap()
            .clone()
    }

    fn set(
        property: &str,
        input: impl Into<PropertyInput>,
    ) -> Result<PropertyValue, SetPropertyError> {
        PropertyValue::from_input(&property_of(property), input.into())
    }

    fn column_of(property: &str, input: impl Into<PropertyInput>) -> SqlValue {
        set(property, input).unwrap().to_column_value().unwrap()
    }

    fn ids_of(property: &str, input: impl Into<PropertyInput>) -> Vec<String> {
        let value = set(property, input).unwrap();
        let ids = value.target_ids().unwrap();
        ids.into_iter().map(str::to_owned).collect()
    }

    fn value(scalar: Scalar) -> PropertyValue {
        PropertyValue::Scalar(Some(scalar))
    }

    fn timestamp_value() -> PropertyValue {
        value(timestamp("2026-12-09T09:30:00Z"))
    }

    fn date_value() -> PropertyValue {
        value(Scalar::Date(FormattedText::Valid(
            Date::new("2026-12-09").unwrap(),
        )))
    }

    fn sql_text(value: &str) -> SqlValue {
        SqlValue::Text(value.to_owned())
    }

    fn mismatched(property: &str) -> SetPropertyError {
        SetPropertyError::MismatchedValue(name(property))
    }

    fn invalid(property: &str) -> SetPropertyError {
        SetPropertyError::InvalidText(name(property))
    }

    #[test]
    fn text_is_read_according_to_the_kind_of_the_property() {
        let due = "2026-12-09T09:30:00Z";
        assert_eq!(set("due_at", due).unwrap(), timestamp_value());
        assert_eq!(set("due_date", "2026-12-09").unwrap(), date_value());
        assert_eq!(column_of("memo", "  free "), sql_text("  free "));
        assert_eq!(column_of("anything", "5"), sql_text("5"));
        assert_eq!(
            set("state", "open").unwrap(),
            PropertyValue::Choice(Some(ChoiceId::new("open")))
        );
        assert_eq!(
            set("parent", "n1").unwrap(),
            PropertyValue::Relation(Some(NoteId::new("n1")))
        );
        assert_eq!(column_of("state", "open"), sql_text("open"));
    }

    #[test]
    fn text_that_does_not_fit_the_kind_is_invalid() {
        assert_eq!(set("due_at", "2026-12-09").unwrap_err(), invalid("due_at"));
        assert_eq!(set("due_at", "").unwrap_err(), invalid("due_at"));
        assert_eq!(
            set("due_date", "2026-12-09T09:30:00Z").unwrap_err(),
            invalid("due_date")
        );
    }

    #[test]
    fn number_text_is_an_integer_when_possible_and_a_finite_real_otherwise() {
        assert_eq!(column_of("score", "3"), SqlValue::Integer(3));
        assert_eq!(
            column_of("score", "-9223372036854775808"),
            SqlValue::Integer(i64::MIN)
        );
        assert_eq!(column_of("score", "3.0"), SqlValue::Real(3.0));
        assert_eq!(column_of("score", "1e3"), SqlValue::Real(1000.0));
        assert_eq!(
            column_of("score", "9223372036854775808"),
            SqlValue::Real(9.223372036854776e18)
        );
        for bad in [
            "", " 3", "3 ", "abc", "NaN", "inf", "-inf", "infinity", "1e400",
        ] {
            assert_eq!(set("score", bad).unwrap_err(), invalid("score"), "{bad:?}");
        }
    }

    #[test]
    fn texts_are_ids_of_a_multiple_property() {
        assert_eq!(ids_of("tag", vec!["b", "a"]), ["b", "a"]);
        assert_eq!(ids_of("tag", ["b", "a"]), ["b", "a"]);
        assert_eq!(ids_of("related", vec!["n".to_owned()]), ["n"]);
        assert!(ids_of("tag", Vec::<&str>::new()).is_empty());
        assert_eq!(
            set("tag", ["a"]).unwrap(),
            PropertyValue::Choices(vec![ChoiceId::new("a")])
        );
        assert_eq!(
            set("related", ["n"]).unwrap(),
            PropertyValue::Relations(vec![NoteId::new("n")])
        );
    }

    #[test]
    fn duplicated_ids_are_rejected() {
        let duplicate = |property: &str| SetPropertyError::DuplicateValue(name(property));
        assert_eq!(
            set("tag", vec!["a", "b", "a"]).unwrap_err(),
            duplicate("tag")
        );
        let related = PropertyValue::Relations(vec![NoteId::new("n"), NoteId::new("n")]);
        assert_eq!(set("related", related).unwrap_err(), duplicate("related"));
    }

    #[test]
    fn inputs_that_do_not_fit_the_shape_of_the_property_are_mismatched() {
        let choice = || ChoiceId::new("a");
        let relation = || NoteId::new("a");
        let cases: Vec<(&str, PropertyInput)> = vec![
            ("tag", "a".into()),
            ("related", "a".into()),
            ("state", vec!["a"].into()),
            ("memo", vec!["a"].into()),
            ("state", PropertyValue::Choices(vec![choice()]).into()),
            ("state", PropertyValue::Relation(Some(relation())).into()),
            ("parent", PropertyValue::Choice(Some(choice())).into()),
            ("parent", PropertyValue::Relations(vec![relation()]).into()),
            ("tag", PropertyValue::Choice(Some(choice())).into()),
            ("tag", PropertyValue::Relations(vec![relation()]).into()),
            ("related", PropertyValue::Choices(vec![choice()]).into()),
            ("memo", PropertyValue::Choice(Some(choice())).into()),
            ("state", PropertyValue::Scalar(None).into()),
        ];
        for (property, input) in cases {
            assert_eq!(
                set(property, input).unwrap_err(),
                mismatched(property),
                "{property}"
            );
        }
    }

    #[test]
    fn values_follow_the_scalar_type() {
        let blob = || value(Scalar::Blob(vec![1, 2]));
        let number = |n: Number| value(Scalar::Number(n));
        let text = || value(Scalar::Text("x".into()));
        assert_eq!(
            column_of("due_at", timestamp_value()),
            sql_text("2026-12-09T09:30:00Z")
        );
        assert_eq!(column_of("due_date", date_value()), sql_text("2026-12-09"));
        assert_eq!(
            column_of("score", number(Number::integer(i64::MIN))),
            SqlValue::Integer(i64::MIN)
        );
        assert_eq!(
            column_of("score", number(Number::real(3.0).unwrap())),
            SqlValue::Real(3.0)
        );
        assert_eq!(column_of("anything", blob()), SqlValue::Blob(vec![1, 2]));
        assert_eq!(
            column_of("anything", timestamp_value()),
            sql_text("2026-12-09T09:30:00Z")
        );
        assert_eq!(column_of("anything", date_value()), sql_text("2026-12-09"));
        assert_eq!(
            column_of("anything", number(Number::integer(3))),
            SqlValue::Integer(3)
        );
        assert_eq!(column_of("memo", text()), sql_text("x"));
        let ng = [
            ("due_at", date_value()),
            ("due_date", timestamp_value()),
            ("memo", number(Number::integer(1))),
            ("memo", blob()),
            ("score", blob()),
            ("score", text()),
            ("due_at", blob()),
            ("due_at", text()),
        ];
        for (property, input) in ng {
            assert_eq!(
                set(property, input).unwrap_err(),
                mismatched(property),
                "{property}"
            );
        }
    }

    #[test]
    fn malformed_text_values_are_mismatched_for_every_scalar_type() {
        let raw = || "x".to_owned();
        let timestamp = value(Scalar::Timestamp(FormattedText::Malformed { raw: raw() }));
        let date = value(Scalar::Date(FormattedText::Malformed { raw: raw() }));
        for property in ["due_at", "due_date", "anything"] {
            for input in [timestamp.clone(), date.clone()] {
                assert_eq!(set(property, input).unwrap_err(), mismatched(property));
            }
        }
    }

    #[test]
    fn none_values_write_null() {
        let none = [
            ("memo", PropertyValue::Scalar(None)),
            ("state", PropertyValue::Choice(None)),
            ("parent", PropertyValue::Relation(None)),
        ];
        for (property, input) in none {
            assert_eq!(column_of(property, input), SqlValue::Null);
        }
    }

    #[test]
    fn references_write_ids() {
        let choices = PropertyValue::Choices(vec![ChoiceId::new("b"), ChoiceId::new("a")]);
        assert_eq!(
            column_of("state", PropertyValue::Choice(Some(ChoiceId::new("open")))),
            sql_text("open")
        );
        assert_eq!(
            column_of("parent", PropertyValue::Relation(Some(NoteId::new("n1")))),
            sql_text("n1")
        );
        assert_eq!(ids_of("tag", choices), ["b", "a"]);
    }

    #[test]
    fn multiple_values_have_no_column_value_and_single_values_have_no_ids() {
        assert_eq!(PropertyValue::Choices(vec![]).to_column_value(), None);
        assert_eq!(PropertyValue::Relations(vec![]).to_column_value(), None);
        assert_eq!(PropertyValue::Choice(None).target_ids(), None);
        assert_eq!(PropertyValue::Scalar(None).target_ids(), None);
    }

    #[test]
    fn empty_values_fit_their_kind() {
        let expected = [
            ("memo", PropertyValue::Scalar(None)),
            ("state", PropertyValue::Choice(None)),
            ("parent", PropertyValue::Relation(None)),
            ("tag", PropertyValue::Choices(vec![])),
            ("related", PropertyValue::Relations(vec![])),
        ];
        for (property, value) in expected {
            let schema = property_of(property);
            assert_eq!(PropertyValue::empty(schema.kind()), value);
            assert!(value.fits(schema.kind()), "{property}");
        }
    }
}
