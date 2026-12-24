pub mod catalog;
pub mod choice;
pub mod note;
pub mod scalar;

mod database;
mod error;
mod sql_util;

pub use database::{
    CreateChoiceError, CreateNoteError, Database, DeleteChoiceError, DeleteNoteError,
    GetCatalogError, GetChoicesError, GetNoteError, GetNotesError, OpenError, RenameChoiceError,
    UpdateNoteError,
};
pub use error::{SqliteError, SqliteErrorKind};
