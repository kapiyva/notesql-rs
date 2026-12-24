use super::{Database, connection};
use crate::catalog::table;
use crate::catalog::{Catalog, NewProperty, NoteSchema, PropertyName, PropertySchema, TableName};
use crate::error::{InternalSqliteError, SqliteError};

impl Database {
    pub fn create_choice_table(&self, name: &str) -> Result<TableName, CreateChoiceTableError> {
        if name.is_empty() {
            return Err(CreateChoiceTableError::EmptyName);
        }
        let name = TableName::new(name);
        if table::name_exists(&self.conn, &name)? {
            return Err(CreateChoiceTableError::NameExists(name));
        }
        connection::with_savepoint(&self.conn, || {
            table::create_choice_table(&self.conn, &name)?;
            let catalog = self.current_catalog()?;
            let stored = catalog.find_choice_table(name.as_str());
            stored.cloned().ok_or(CreateChoiceTableError::NotStored)
        })
    }

    pub fn create_note_table(&self, name: &str) -> Result<NoteSchema, CreateNoteTableError> {
        if name.is_empty() {
            return Err(CreateNoteTableError::EmptyName);
        }
        let name = TableName::new(name);
        if table::name_exists(&self.conn, &name)? {
            return Err(CreateNoteTableError::NameExists(name));
        }
        connection::with_savepoint(&self.conn, || {
            table::create_note_table(&self.conn, &name)?;
            let catalog = self.current_catalog()?;
            let stored = catalog.find_note_schema(name.as_str());
            stored.cloned().ok_or(CreateNoteTableError::NotStored)
        })
    }

    /// relations は相手のノートテーブルにも reverse_property を足し、返すのは note_table のスキーマ
    pub fn add_property(
        &self,
        note_table: &str,
        property: NewProperty,
    ) -> Result<NoteSchema, AddPropertyError> {
        let catalog = self.current_catalog()?;
        let schema = catalog
            .find_note_schema(note_table)
            .ok_or_else(|| AddPropertyError::NotNoteTable(note_table.to_owned()))?;
        let target = find_target(&catalog, &property)?;
        let added = property.to_property_schema(schema.table());
        let reverse = property.to_reverse_property_schema(schema.table());
        if schema.find_property(property.name()).is_some() {
            return Err(AddPropertyError::PropertyExists {
                table: schema.table().clone(),
                property: property.name().clone(),
            });
        }
        if let (Some(target), Some(reverse)) = (target, &reverse)
            && target.find_property(reverse.name()).is_some()
        {
            return Err(AddPropertyError::PropertyExists {
                table: target.table().clone(),
                property: reverse.name().clone(),
            });
        }
        if let Some(junction) = added.kind().owner_column().map(|c| c.junction_table())
            && table::name_exists(&self.conn, junction)?
        {
            return Err(AddPropertyError::JunctionTableExists(junction.clone()));
        }
        connection::with_savepoint(&self.conn, || {
            table::add_property(&self.conn, schema.table(), &added)?;
            let catalog = self.current_catalog()?;
            let stored = stored_schema(&catalog, schema.table(), &added);
            let reverse_stored = match (target, &reverse) {
                (Some(target), Some(reverse)) => {
                    stored_schema(&catalog, target.table(), reverse).is_some()
                }
                _ => true,
            };
            stored
                .filter(|_| reverse_stored)
                .ok_or(AddPropertyError::NotStored)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CreateChoiceTableError {
    #[error("the table name must not be empty")]
    EmptyName,
    #[error("the name {0} is already used by a table, view or index")]
    NameExists(TableName),
    #[error("the created table could not be read back")]
    NotStored,
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for CreateChoiceTableError {
    fn from(err: InternalSqliteError) -> Self {
        Self::Sqlite(err.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CreateNoteTableError {
    #[error("the table name must not be empty")]
    EmptyName,
    #[error("the name {0} is already used by a table, view or index")]
    NameExists(TableName),
    #[error("the created table could not be read back")]
    NotStored,
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for CreateNoteTableError {
    fn from(err: InternalSqliteError) -> Self {
        Self::Sqlite(err.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum AddPropertyError {
    #[error("{0:?} is not a note table")]
    NotNoteTable(String),
    #[error("{0} is not a choice table")]
    NotChoiceTable(TableName),
    #[error("the relation target {0} is not a note table")]
    NotTargetNoteTable(TableName),
    #[error("{table} already has the property {property}")]
    PropertyExists {
        table: TableName,
        property: PropertyName,
    },
    #[error("the name {0} for the junction table is already used")]
    JunctionTableExists(TableName),
    #[error("the added property could not be read back")]
    NotStored,
    #[error(transparent)]
    Sqlite(SqliteError),
}

impl From<InternalSqliteError> for AddPropertyError {
    fn from(err: InternalSqliteError) -> Self {
        Self::Sqlite(err.into())
    }
}

fn find_target<'a>(
    catalog: &'a Catalog,
    property: &NewProperty,
) -> Result<Option<&'a NoteSchema>, AddPropertyError> {
    if let Some(choice_table) = property.choice_table() {
        catalog
            .find_choice_table(choice_table.as_str())
            .ok_or_else(|| AddPropertyError::NotChoiceTable(choice_table.clone()))?;
    }
    property
        .note_table()
        .map(|note_table| {
            catalog
                .find_note_schema(note_table.as_str())
                .ok_or_else(|| AddPropertyError::NotTargetNoteTable(note_table.clone()))
        })
        .transpose()
}

fn stored_schema(
    catalog: &Catalog,
    note_table: &TableName,
    property: &PropertySchema,
) -> Option<NoteSchema> {
    let schema = catalog.find_note_schema(note_table.as_str())?;
    schema
        .properties()
        .contains(property)
        .then(|| schema.clone())
}
