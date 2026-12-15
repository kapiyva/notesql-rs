pub mod catalog;
pub mod choice;
pub mod note;
pub mod scalar;

mod database;
mod error;

pub use database::{Database, GetCatalogError, OpenError};
pub use error::SqliteError;
