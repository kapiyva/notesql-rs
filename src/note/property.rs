use rusqlite::types::Value as SqlValue;

use super::NoteId;
use crate::catalog::{Cardinality, PropertyKind, PropertyName, ScalarType};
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

fn reference_id(stored: SqlValue) -> Option<String> {
    match stored {
        SqlValue::Text(id) => Some(id),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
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
}
