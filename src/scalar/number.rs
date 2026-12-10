#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum NumberError {
    #[error("number must not be NaN")]
    NaN,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Number(Repr);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Repr {
    Integer(i64),
    Real(f64),
}

impl Number {
    pub fn integer(value: i64) -> Self {
        Self(Repr::Integer(value))
    }

    pub fn real(value: f64) -> Result<Self, NumberError> {
        // SQLite は NaN を NULL として保存するので、値として受け付けると読み戻せない。
        if value.is_nan() {
            return Err(NumberError::NaN);
        }
        Ok(Self(Repr::Real(value)))
    }

    pub fn as_integer(&self) -> Option<i64> {
        match self.0 {
            Repr::Integer(v) => Some(v),
            Repr::Real(_) => None,
        }
    }

    pub fn as_real(&self) -> Option<f64> {
        match self.0 {
            Repr::Integer(_) => None,
            Repr::Real(v) => Some(v),
        }
    }
}

impl std::fmt::Display for Number {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Repr::Integer(v) => v.fmt(f),
            Repr::Real(v) => v.fmt(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_nan() {
        assert_eq!(Number::real(f64::NAN), Err(NumberError::NaN));
    }

    #[test]
    fn accepts_infinities() {
        let inf = Number::real(f64::INFINITY).unwrap();
        let neg_inf = Number::real(f64::NEG_INFINITY).unwrap();
        assert_eq!(inf.as_real(), Some(f64::INFINITY));
        assert_eq!(neg_inf.as_real(), Some(f64::NEG_INFINITY));
    }

    #[test]
    fn keeps_integer_and_real_apart() {
        assert_eq!(Number::integer(3).as_integer(), Some(3));
        assert_eq!(Number::integer(3).as_real(), None);
        assert_eq!(Number::real(1.5).unwrap().as_real(), Some(1.5));
        assert_eq!(Number::real(1.5).unwrap().as_integer(), None);
    }
}
