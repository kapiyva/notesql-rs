pub(crate) fn quote_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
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
}
