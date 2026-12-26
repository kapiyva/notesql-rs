use super::classified_tables::is_required_note_column;
use super::{
    Cardinality, Catalog, ColumnName, JUNCTION_OWNER_COLUMN, PropertyKind, PropertyName,
    PropertySchema, ScalarType, TableName,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewProperty {
    name: PropertyName,
    kind: NewPropertyKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum NewPropertyKind {
    Scalar(ScalarType),
    Choice(TableName),
    Choices(TableName),
    Relation(TableName),
    Relations(TableName),
}

impl NewProperty {
    pub fn text(name: &str) -> Result<Self, NewPropertyError> {
        Self::scalar(name, ScalarType::Text)
    }

    pub fn number(name: &str) -> Result<Self, NewPropertyError> {
        Self::scalar(name, ScalarType::Number)
    }

    pub fn timestamp(name: &str) -> Result<Self, NewPropertyError> {
        Self::scalar(name, ScalarType::Timestamp)
    }

    pub fn date(name: &str) -> Result<Self, NewPropertyError> {
        Self::scalar(name, ScalarType::Date)
    }

    pub fn choice(name: &str, table: &str) -> Result<Self, NewPropertyError> {
        Self::reference(name, table, NewPropertyKind::Choice)
    }

    pub fn choices(name: &str, table: &str) -> Result<Self, NewPropertyError> {
        Self::multiple_reference(name, table, NewPropertyKind::Choices)
    }

    pub fn relation(name: &str, table: &str) -> Result<Self, NewPropertyError> {
        Self::reference(name, table, NewPropertyKind::Relation)
    }

    pub fn relations(name: &str, table: &str) -> Result<Self, NewPropertyError> {
        Self::multiple_reference(name, table, NewPropertyKind::Relations)
    }

    pub(crate) fn name(&self) -> &PropertyName {
        &self.name
    }

    pub(crate) fn to_property_schema(
        &self,
        note_table: &TableName,
        catalog: &Catalog,
    ) -> Result<PropertySchema, TargetTableError> {
        let multiple = || Cardinality::Multiple {
            junction_table: self.junction_table_name(note_table),
        };
        let kind = match &self.kind {
            NewPropertyKind::Scalar(scalar_type) => PropertyKind::Scalar(*scalar_type),
            NewPropertyKind::Choice(table) => PropertyKind::Choice {
                table: existing_choice_table(catalog, table)?,
                cardinality: Cardinality::Single,
            },
            NewPropertyKind::Choices(table) => PropertyKind::Choice {
                table: existing_choice_table(catalog, table)?,
                cardinality: multiple(),
            },
            NewPropertyKind::Relation(table) => PropertyKind::Relation {
                table: existing_note_table(catalog, table)?,
                cardinality: Cardinality::Single,
            },
            NewPropertyKind::Relations(table) => PropertyKind::Relation {
                table: existing_note_table(catalog, table)?,
                cardinality: multiple(),
            },
        };
        Ok(PropertySchema::new(self.name.clone(), kind))
    }

    fn junction_table_name(&self, note_table: &TableName) -> TableName {
        TableName::new(format!("{}_{}", note_table.as_str(), self.name.as_str()))
    }

    fn scalar(name: &str, scalar_type: ScalarType) -> Result<Self, NewPropertyError> {
        let expected = match scalar_type {
            ScalarType::Timestamp => Suffix::At,
            ScalarType::Date => Suffix::Date,
            _ => Suffix::None,
        };
        Ok(Self {
            name: checked_name(name, expected)?,
            kind: NewPropertyKind::Scalar(scalar_type),
        })
    }

    fn reference(
        name: &str,
        table: &str,
        kind: fn(TableName) -> NewPropertyKind,
    ) -> Result<Self, NewPropertyError> {
        Ok(Self {
            name: checked_name(name, Suffix::None)?,
            kind: kind(checked_table(table)?),
        })
    }

    fn multiple_reference(
        name: &str,
        table: &str,
        kind: fn(TableName) -> NewPropertyKind,
    ) -> Result<Self, NewPropertyError> {
        if ColumnName::new(name) == ColumnName::new(JUNCTION_OWNER_COLUMN) {
            return Err(NewPropertyError::ReservedName(PropertyName::new(name)));
        }
        Self::reference(name, table, kind)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum NewPropertyError {
    #[error("names must not be empty")]
    EmptyName,
    #[error(
        "{0} is reserved: fixed columns of the note table cannot be property names, and owner cannot name a property with multiple values"
    )]
    ReservedName(PropertyName),
    #[error("the ending of {0} does not match its kind (_at is a timestamp, _date is a date)")]
    SuffixMismatch(PropertyName),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TargetTableError {
    NotChoiceTable(TableName),
    NotNoteTable(TableName),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Suffix {
    None,
    At,
    Date,
}

fn suffix_of(name: &str) -> Suffix {
    let name = name.to_ascii_lowercase();
    if name.ends_with("_at") {
        Suffix::At
    } else if name.ends_with("_date") {
        Suffix::Date
    } else {
        Suffix::None
    }
}

fn checked_name(name: &str, expected: Suffix) -> Result<PropertyName, NewPropertyError> {
    if name.is_empty() {
        return Err(NewPropertyError::EmptyName);
    }
    let property = PropertyName::new(name);
    if is_required_note_column(&ColumnName::new(name)) {
        return Err(NewPropertyError::ReservedName(property));
    }
    if suffix_of(name) != expected {
        return Err(NewPropertyError::SuffixMismatch(property));
    }
    Ok(property)
}

fn checked_table(name: &str) -> Result<TableName, NewPropertyError> {
    if name.is_empty() {
        return Err(NewPropertyError::EmptyName);
    }
    Ok(TableName::new(name))
}

fn existing_choice_table(
    catalog: &Catalog,
    table: &TableName,
) -> Result<TableName, TargetTableError> {
    catalog
        .find_choice_table(table.as_str())
        .cloned()
        .ok_or_else(|| TargetTableError::NotChoiceTable(table.clone()))
}

fn existing_note_table(
    catalog: &Catalog,
    table: &TableName,
) -> Result<TableName, TargetTableError> {
    catalog
        .find_note_schema(table.as_str())
        .map(|schema| schema.table().clone())
        .ok_or_else(|| TargetTableError::NotNoteTable(table.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::RawTables;
    use crate::schema::raw_table::test_support::{choice, note};

    type Constructor = fn(&str) -> Result<NewProperty, NewPropertyError>;

    fn named(name: &str) -> PropertyName {
        PropertyName::new(name)
    }

    #[test]
    fn scalar_names_follow_the_suffix_of_their_kind() {
        let cases: [(&str, Constructor, &str, bool); 16] = [
            ("text", NewProperty::text, "memo", true),
            ("text", NewProperty::text, "due_at", false),
            ("text", NewProperty::text, "due_date", false),
            ("number", NewProperty::number, "score", true),
            ("number", NewProperty::number, "score_at", false),
            ("number", NewProperty::number, "score_date", false),
            ("timestamp", NewProperty::timestamp, "due_at", true),
            ("timestamp", NewProperty::timestamp, "due_AT", true),
            ("timestamp", NewProperty::timestamp, "due", false),
            ("timestamp", NewProperty::timestamp, "due_date", false),
            ("date", NewProperty::date, "due_date", true),
            ("date", NewProperty::date, "due_DATE", true),
            ("date", NewProperty::date, "due", false),
            ("date", NewProperty::date, "due_at", false),
            ("date", NewProperty::date, "date", false),
            ("timestamp", NewProperty::timestamp, "_at", true),
        ];
        for (kind, construct, name, valid) in cases {
            let result = construct(name);
            if valid {
                assert_eq!(result.unwrap().name().as_str(), name, "{kind} {name}");
            } else {
                assert_eq!(
                    result.unwrap_err(),
                    NewPropertyError::SuffixMismatch(named(name)),
                    "{kind} {name}"
                );
            }
        }
    }

    #[test]
    fn reference_names_must_not_end_with_either_suffix() {
        type Construct = fn(&str, &str) -> Result<NewProperty, NewPropertyError>;
        let constructors: [Construct; 4] = [
            NewProperty::choice,
            NewProperty::choices,
            NewProperty::relation,
            NewProperty::relations,
        ];
        for construct in constructors {
            assert!(construct("status", "t").is_ok());
            for name in ["x_at", "x_date", "x_AT", "x_Date"] {
                assert_eq!(
                    construct(name, "t").unwrap_err(),
                    NewPropertyError::SuffixMismatch(named(name))
                );
            }
        }
    }

    #[test]
    fn fixed_note_columns_are_rejected_for_every_kind() {
        for name in ["id", "Title", "BODY", "created_at", "Updated_At"] {
            let reserved = NewPropertyError::ReservedName(named(name));
            assert_eq!(NewProperty::text(name).unwrap_err(), reserved);
            assert_eq!(NewProperty::number(name).unwrap_err(), reserved);
            assert_eq!(NewProperty::timestamp(name).unwrap_err(), reserved);
            assert_eq!(NewProperty::date(name).unwrap_err(), reserved);
            assert_eq!(NewProperty::choice(name, "t").unwrap_err(), reserved);
            assert_eq!(NewProperty::choices(name, "t").unwrap_err(), reserved);
            assert_eq!(NewProperty::relation(name, "t").unwrap_err(), reserved);
            assert_eq!(NewProperty::relations(name, "t").unwrap_err(), reserved);
        }
    }

    #[test]
    fn owner_is_reserved_only_for_multiple_references() {
        for name in ["owner", "Owner", "OWNER"] {
            let reserved = NewPropertyError::ReservedName(named(name));
            assert_eq!(NewProperty::choices(name, "t").unwrap_err(), reserved);
            assert_eq!(NewProperty::relations(name, "t").unwrap_err(), reserved);
            assert!(NewProperty::text(name).is_ok());
            assert!(NewProperty::number(name).is_ok());
            assert!(NewProperty::choice(name, "t").is_ok());
            assert!(NewProperty::relation(name, "t").is_ok());
        }
        assert!(NewProperty::relations("owner_id", "t").is_ok());
    }

    #[test]
    fn empty_names_are_rejected_including_table() {
        let empty = NewPropertyError::EmptyName;
        assert_eq!(NewProperty::text("").unwrap_err(), empty);
        assert_eq!(NewProperty::timestamp("").unwrap_err(), empty);
        assert_eq!(NewProperty::choice("", "t").unwrap_err(), empty);
        assert_eq!(NewProperty::choice("c", "").unwrap_err(), empty);
        assert_eq!(NewProperty::choices("c", "").unwrap_err(), empty);
        assert_eq!(NewProperty::relation("c", "").unwrap_err(), empty);
        assert_eq!(NewProperty::relations("", "t").unwrap_err(), empty);
        assert_eq!(NewProperty::relations("p", "").unwrap_err(), empty);
    }

    #[test]
    fn to_property_schema_rejects_targets_of_another_kind_or_missing() {
        let catalog = Catalog::parse(RawTables(vec![note("n", &[], Vec::new()), choice("c")]));
        let convert = |property: Result<NewProperty, NewPropertyError>| {
            property
                .unwrap()
                .to_property_schema(&TableName::new("n"), &catalog)
        };
        for table in ["n", "missing"] {
            let expected = Err(TargetTableError::NotChoiceTable(TableName::new(table)));
            assert_eq!(convert(NewProperty::choice("p", table)), expected);
            assert_eq!(convert(NewProperty::choices("p", table)), expected);
        }
        for table in ["c", "missing"] {
            let expected = Err(TargetTableError::NotNoteTable(TableName::new(table)));
            assert_eq!(convert(NewProperty::relation("p", table)), expected);
            assert_eq!(convert(NewProperty::relations("p", table)), expected);
        }
    }
}
