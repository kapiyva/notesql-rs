use std::cmp::Ordering;
use std::hash::{Hash, Hasher};

pub(crate) fn eq_identifiers(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

pub(crate) fn hash_identifier<H: Hasher>(name: &str, state: &mut H) {
    name.to_ascii_lowercase().hash(state)
}

pub(crate) fn cmp_identifiers(a: &str, b: &str) -> Ordering {
    a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase())
}

pub(crate) fn quote_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub(crate) fn quote_literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_in_double_quotes() {
        assert_eq!(quote_identifier("todo_tag"), "\"todo_tag\"");
    }

    #[test]
    fn doubles_inner_quotes() {
        assert_eq!(quote_identifier("we\"ird order"), "\"we\"\"ird order\"");
    }

    #[test]
    fn quote_literal_doubles_inner_single_quotes() {
        assert_eq!(quote_literal("tag"), "'tag'");
        assert_eq!(quote_literal("it's"), "'it''s'");
    }
}
