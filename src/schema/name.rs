mod column_name;
mod property_name;
mod table_name;

pub use column_name::ColumnName;
pub use property_name::PropertyName;
pub use table_name::TableName;

use std::cmp::Ordering;
use std::hash::{Hash, Hasher};

fn eq_identifiers(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn hash_identifier<H: Hasher>(name: &str, state: &mut H) {
    name.to_ascii_lowercase().hash(state)
}

fn cmp_identifiers(a: &str, b: &str) -> Ordering {
    a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase())
}
