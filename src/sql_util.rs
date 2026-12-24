mod write;

pub(crate) use write::{ColumnValues, insert, update};

pub(crate) fn quote_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub(crate) fn quote_literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

#[cfg_attr(not(test), expect(dead_code))]
pub(crate) fn parameter_name(column: &str) -> String {
    let hex: String = column.bytes().map(|byte| format!("{byte:02x}")).collect();
    format!(":p_{hex}")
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

    #[test]
    fn parameter_name_is_the_hex_of_the_utf8_bytes() {
        assert_eq!(parameter_name("due_at"), ":p_6475655f6174");
        assert_eq!(parameter_name("日"), ":p_e697a5");
        assert_eq!(parameter_name(""), ":p_");
    }

    #[test]
    fn parameter_name_only_uses_characters_valid_in_a_parameter() {
        let name = parameter_name("we\"ird -col'");
        assert!(
            name[1..]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        );
    }
}
