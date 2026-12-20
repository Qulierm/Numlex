//! What a line evaluates to.

use crate::dates::Date;
use crate::geo::{DMSParts, GeoCoordinate};
use crate::number::{NumericKind, Rational};
use std::borrow::Cow;

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Number { value: f64, unit: Option<String>, kind: NumericKind, fraction: Option<Rational> },
    /// An assignment shows its value like a number.
    Variable { name: String, value: f64, kind: NumericKind, fraction: Option<Rational> },
    /// Exact 64-bit integers, shown in base 2, 8, 10 or 16.
    Integer { value: i64, radix: u32 },
    IntegerVariable { name: String, value: i64, radix: u32 },
    Money { value: f64, code: String },
    Date { date: Date, show_year: bool },
    Boolean(bool),
    /// A resolved place: its name, optional country and coordinate.
    Location { name: String, country: Option<String>, coordinate: GeoCoordinate },
    /// A decimal degree split into degrees, minutes and seconds.
    Dms(DMSParts),
    Error(Cow<'static, str>),
}

impl Answer {
    pub fn number(value: f64, unit: Option<String>) -> Answer {
        Answer::Number { value, unit, kind: NumericKind::Plain, fraction: None }
    }

    pub fn of_kind(value: f64, kind: NumericKind) -> Answer {
        Answer::Number { value, unit: None, kind, fraction: None }
    }

    pub fn error(message: impl Into<Cow<'static, str>>) -> Answer {
        Answer::Error(message.into())
    }

    pub fn invalid() -> Answer {
        Answer::error("Invalid expression")
    }
}
