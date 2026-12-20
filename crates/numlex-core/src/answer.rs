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
    /// A wall-clock value (an instant of day), with a whole-day offset.
    Clock {
        hour: i64,
        minute: i64,
        second: i64,
        has_seconds: bool,
        day_offset: i32,
    },
    /// An elapsed/laptime value in seconds.
    Laptime { seconds: f64 },
    /// A calendar date-time: wall components plus the UTC offset of the
    /// presentation zone; `iso` selects the canonical ISO 8601 text.
    DateTime {
        year: i64,
        month: i64,
        day: i64,
        hour: i64,
        minute: i64,
        second: i64,
        has_seconds: bool,
        utc_offset_seconds: i32,
        iso: bool,
    },
    /// An epoch-seconds value.
    Timestamp { seconds: f64 },
    /// A video timecode: total frames at a frame rate.
    Timecode { frames: i64, fps: i32 },
    /// A whole frame count.
    FrameCount { frames: i64 },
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
