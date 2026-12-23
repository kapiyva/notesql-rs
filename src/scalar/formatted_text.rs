#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FormattedText<T> {
    Valid(T),
    /// 保存されていた値の文字列。数値は文字列にしたもの、BLOB は不正なバイトを U+FFFD にした UTF-8
    #[non_exhaustive]
    Malformed {
        raw: String,
    },
}

impl<T> FormattedText<T> {
    pub(crate) fn parse<E>(text: String, parse: impl FnOnce(String) -> Result<T, E>) -> Self {
        match parse(text.clone()) {
            Ok(value) => Self::Valid(value),
            Err(_) => Self::Malformed { raw: text },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scalar::{Date, Timestamp};

    #[test]
    fn text_in_the_form_is_valid() {
        let parsed = FormattedText::parse("2026-12-09".to_owned(), Date::new);
        assert_eq!(
            parsed,
            FormattedText::Valid(Date::new("2026-12-09").unwrap())
        );
    }

    #[test]
    fn other_text_is_kept_as_malformed() {
        let parsed = FormattedText::parse("2026-12-09 09:30:00".to_owned(), Timestamp::new);
        assert_eq!(
            parsed,
            FormattedText::Malformed {
                raw: "2026-12-09 09:30:00".to_owned()
            }
        );
    }
}
