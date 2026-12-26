use super::{Database, connection};
use crate::error::{InternalSqliteError, SqliteError};
use crate::schema::table;
use crate::schema::{
    Catalog, NewProperty, NoteSchema, PropertyName, PropertySchema, TableName, TargetTableError,
};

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

    pub fn add_property(
        &self,
        note_table: &str,
        property: NewProperty,
    ) -> Result<NoteSchema, AddPropertyError> {
        let catalog = self.current_catalog()?;
        let schema = catalog
            .find_note_schema(note_table)
            .ok_or_else(|| AddPropertyError::NotNoteTable(note_table.to_owned()))?;
        let added = property.to_property_schema(schema.table(), &catalog)?;
        if schema.find_property(property.name()).is_some() {
            return Err(AddPropertyError::PropertyExists {
                table: schema.table().clone(),
                property: property.name().clone(),
            });
        }
        if let Some(junction) = added.kind().junction_table()
            && table::name_exists(&self.conn, junction)?
        {
            return Err(AddPropertyError::JunctionTableExists(junction.clone()));
        }
        connection::with_savepoint(&self.conn, || {
            table::add_property(&self.conn, schema.table(), &added)?;
            let catalog = self.current_catalog()?;
            stored_schema(&catalog, schema.table(), &added).ok_or(AddPropertyError::NotStored)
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

impl From<TargetTableError> for AddPropertyError {
    fn from(err: TargetTableError) -> Self {
        match err {
            TargetTableError::NotChoiceTable(table) => Self::NotChoiceTable(table),
            TargetTableError::NotNoteTable(table) => Self::NotTargetNoteTable(table),
        }
    }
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
