#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum DateError {
    #[error("date must be in the form YYYY-MM-DD and exist on the calendar: {0:?}")]
    Invalid(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Date(String);

impl Date {
    pub fn new(value: impl Into<String>) -> Result<Self, DateError> {
        let value = value.into();
        if !is_calendar_date(value.as_bytes()) {
            return Err(DateError::Invalid(value));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Date {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

pub(super) fn is_calendar_date(s: &[u8]) -> bool {
    if s.len() != 10 || s[4] != b'-' || s[7] != b'-' {
        return false;
    }
    let (Some(year), Some(month), Some(day)) =
        (digits(&s[0..4]), digits(&s[5..7]), digits(&s[8..10]))
    else {
        return false;
    };
    (1..=12).contains(&month) && (1..=days_in_month(year, month)).contains(&day)
}

pub(super) fn digits(s: &[u8]) -> Option<u32> {
    s.iter().try_fold(0u32, |acc, &b| {
        b.is_ascii_digit().then(|| acc * 10 + u32::from(b - b'0'))
    })
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 31,
    }
}

fn is_leap_year(year: u32) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_calendar_dates() {
        for ok in [
            "2026-12-09",
            "2024-02-29",
            "2000-02-29",
            "2026-01-31",
            "2026-12-31",
            "2026-02-28",
            "2026-10-31",
            "2026-11-30",
        ] {
            assert!(Date::new(ok).is_ok(), "{ok:?}");
        }
    }

    #[test]
    fn rejects_dates_not_on_the_calendar() {
        for bad in [
            "2026-02-29",
            "1900-02-29",
            "2026-04-31",
            "2026-06-31",
            "2026-09-31",
            "2026-11-31",
            "2026-00-10",
            "2026-01-00",
            "2026-13-01",
        ] {
            assert!(Date::new(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn rejects_other_forms() {
        for bad in [
            "",
            "2026-1-10",
            "2026/01/10",
            "２０２６-01-10",
            "2026-0a-10",
            "+026-01-10",
            "2026-01-1 ",
            "2026-12-090",
            "2026-12-09T09:30:00Z",
        ] {
            assert!(Date::new(bad).is_err(), "{bad:?}");
        }
    }
}
