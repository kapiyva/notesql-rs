use super::classified_tables::is_required_note_column;
use super::{
    Cardinality, ColumnName, OwnerColumn, PropertyKind, PropertyName, PropertySchema, ScalarType,
    TableName,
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
    Relations {
        target_table: TableName,
        reverse_property: PropertyName,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct NewRelations<'a> {
    pub property: &'a str,
    pub target_table: &'a str,
    pub reverse_property: &'a str,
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
        Self::reference(name, table, NewPropertyKind::Choices)
    }

    pub fn relation(name: &str, table: &str) -> Result<Self, NewPropertyError> {
        Self::reference(name, table, NewPropertyKind::Relation)
    }

    pub fn relations(relations: NewRelations) -> Result<Self, NewPropertyError> {
        let NewRelations {
            property,
            target_table,
            reverse_property,
        } = relations;
        let name = checked_name(property, Suffix::None)?;
        let target_table = checked_table(target_table)?;
        let reverse_property = checked_name(reverse_property, Suffix::None)?;
        if name == reverse_property {
            return Err(NewPropertyError::SameAsReverse(name));
        }
        Ok(Self {
            name,
            kind: NewPropertyKind::Relations {
                target_table,
                reverse_property,
            },
        })
    }

    pub(crate) fn name(&self) -> &PropertyName {
        &self.name
    }

    pub(crate) fn choice_table(&self) -> Option<&TableName> {
        match &self.kind {
            NewPropertyKind::Choice(table) | NewPropertyKind::Choices(table) => Some(table),
            _ => None,
        }
    }

    pub(crate) fn note_table(&self) -> Option<&TableName> {
        match &self.kind {
            NewPropertyKind::Relation(table)
            | NewPropertyKind::Relations {
                target_table: table,
                ..
            } => Some(table),
            _ => None,
        }
    }

    pub(crate) fn to_property_schema(&self, note_table: &TableName) -> PropertySchema {
        let kind = match &self.kind {
            NewPropertyKind::Scalar(scalar_type) => PropertyKind::Scalar(*scalar_type),
            NewPropertyKind::Choice(table) => PropertyKind::Choice {
                table: table.clone(),
                cardinality: Cardinality::Single,
            },
            NewPropertyKind::Relation(table) => PropertyKind::Relation {
                table: table.clone(),
                cardinality: Cardinality::Single,
            },
            NewPropertyKind::Choices(table) => PropertyKind::Choice {
                table: table.clone(),
                cardinality: self.multiple(note_table, note_table.as_str()),
            },
            NewPropertyKind::Relations {
                target_table,
                reverse_property,
            } => PropertyKind::Relation {
                table: target_table.clone(),
                cardinality: self.multiple(note_table, reverse_property.as_str()),
            },
        };
        PropertySchema::new(self.name.clone(), kind)
    }

    pub(crate) fn to_reverse_property_schema(
        &self,
        note_table: &TableName,
    ) -> Option<PropertySchema> {
        let NewPropertyKind::Relations {
            reverse_property, ..
        } = &self.kind
        else {
            return None;
        };
        let kind = PropertyKind::Relation {
            table: note_table.clone(),
            cardinality: self.multiple(note_table, self.name.as_str()),
        };
        Some(PropertySchema::new(reverse_property.clone(), kind))
    }

    fn multiple(&self, note_table: &TableName, owner_column: &str) -> Cardinality {
        let junction = TableName::new(format!("{}_{}", note_table.as_str(), self.name.as_str()));
        Cardinality::Multiple(OwnerColumn::new(junction, ColumnName::new(owner_column)))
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
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum NewPropertyError {
    #[error("names must not be empty")]
    EmptyName,
    #[error("{0} is a fixed column of the note table")]
    ReservedName(PropertyName),
    #[error("the ending of {0} does not match its kind (_at is a timestamp, _date is a date)")]
    SuffixMismatch(PropertyName),
    #[error("the property and its reverse property are both named {0}")]
    SameAsReverse(PropertyName),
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

#[cfg(test)]
mod tests {
    use super::*;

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
        let constructors: [Construct; 3] = [
            NewProperty::choice,
            NewProperty::choices,
            NewProperty::relation,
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
        let relations = |property, reverse| {
            NewProperty::relations(NewRelations {
                property,
                target_table: "t",
                reverse_property: reverse,
            })
        };
        assert!(relations("a", "b").is_ok());
        assert_eq!(
            relations("a_at", "b").unwrap_err(),
            NewPropertyError::SuffixMismatch(named("a_at"))
        );
        assert_eq!(
            relations("a", "b_date").unwrap_err(),
            NewPropertyError::SuffixMismatch(named("b_date"))
        );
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
            let as_property = NewRelations {
                property: name,
                target_table: "t",
                reverse_property: "r",
            };
            assert_eq!(NewProperty::relations(as_property).unwrap_err(), reserved);
            let as_reverse = NewRelations {
                property: "p",
                target_table: "t",
                reverse_property: name,
            };
            assert_eq!(NewProperty::relations(as_reverse).unwrap_err(), reserved);
        }
    }

    #[test]
    fn empty_names_are_rejected_including_table_and_reverse() {
        let empty = NewPropertyError::EmptyName;
        assert_eq!(NewProperty::text("").unwrap_err(), empty);
        assert_eq!(NewProperty::timestamp("").unwrap_err(), empty);
        assert_eq!(NewProperty::choice("", "t").unwrap_err(), empty);
        assert_eq!(NewProperty::choice("c", "").unwrap_err(), empty);
        assert_eq!(NewProperty::choices("c", "").unwrap_err(), empty);
        assert_eq!(NewProperty::relation("c", "").unwrap_err(), empty);
        let relations = |property, target_table, reverse_property| {
            NewProperty::relations(NewRelations {
                property,
                target_table,
                reverse_property,
            })
        };
        assert_eq!(relations("", "t", "r").unwrap_err(), empty);
        assert_eq!(relations("p", "", "r").unwrap_err(), empty);
        assert_eq!(relations("p", "t", "").unwrap_err(), empty);
    }

    #[test]
    fn relations_reject_the_same_name_ignoring_ascii_case() {
        let relations = |property, reverse_property| {
            NewProperty::relations(NewRelations {
                property,
                target_table: "t",
                reverse_property,
            })
        };
        assert_eq!(
            relations("Task", "task").unwrap_err(),
            NewPropertyError::SameAsReverse(named("Task"))
        );
        assert!(relations("É", "é").is_ok());
    }
}
