use super::date::{digits, is_calendar_date};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TimestampError {
    #[error("timestamp must be a UTC time in the form YYYY-MM-DDTHH:MM:SSZ: {0:?}")]
    Invalid(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Timestamp(String);

impl Timestamp {
    #[cfg_attr(not(test), expect(dead_code))]
    pub(crate) const NOW_SQL: &str = "strftime('%Y-%m-%dT%H:%M:%SZ', 'now')";

    /// 規約4の書式 `YYYY-MM-DDTHH:MM:SSZ`(UTC・秒まで)だけを受け付ける。
    pub fn new(value: impl Into<String>) -> Result<Self, TimestampError> {
        let value = value.into();
        if !is_timestamp(value.as_bytes()) {
            return Err(TimestampError::Invalid(value));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Timestamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

fn is_timestamp(s: &[u8]) -> bool {
    s.len() == 20
        && is_calendar_date(&s[..10])
        && s[10] == b'T'
        && s[13] == b':'
        && s[16] == b':'
        && s[19] == b'Z'
        && matches!(digits(&s[11..13]), Some(0..=23))
        && matches!(digits(&s[14..16]), Some(0..=59))
        && matches!(digits(&s[17..19]), Some(0..=59))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn now_sql_makes_a_valid_timestamp() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let sql = format!("SELECT {}", Timestamp::NOW_SQL);
        let now: String = conn.query_row(&sql, [], |row| row.get(0)).unwrap();
        assert!(Timestamp::new(now).is_ok());
    }

    #[test]
    fn accepts_the_convention_form() {
        let ts = Timestamp::new("2026-12-09T09:30:00Z").unwrap();
        assert_eq!(ts.as_str(), "2026-12-09T09:30:00Z");
    }

    #[test]
    fn rejects_other_forms() {
        for bad in [
            "",
            "2026-12-09",
            "2026-12-09T09:30:00.000Z",
            "2026-12-09T09:30:00+09:00",
            "2026-12-09 09:30:00Z",
            "2026-12-09T24:00:00Z",
            "2026-12-09T09:60:00Z",
            "2026-12-09T09:30:60Z",
            "2026-02-30T09:30:00Z",
            "２０２６-12-09T09:30:00Z",
            "2026-12-09T0a:30:00Z",
            "2026-12-09T+9:30:00Z",
            "2026-12-09t09:30:00Z",
            "2026-12-09T09:30:00z",
            "2026-12-09T09:30:00Zjunk",
        ] {
            assert!(Timestamp::new(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn orders_like_time() {
        let earlier = Timestamp::new("2026-12-09T23:59:59Z").unwrap();
        let later = Timestamp::new("2026-12-10T00:00:00Z").unwrap();
        assert!(earlier < later);
    }
}
