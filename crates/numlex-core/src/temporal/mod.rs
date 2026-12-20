//! Temporal engine lanes: timezones, clocks, timestamps, timecodes,
//! timespans, special dates and the work calendar.

pub mod clock;
pub mod context;
pub mod display;
pub mod duration_literal;
pub mod holiday_catalog;
pub mod special_date;
pub mod timecode;
pub mod timespan;
pub mod timestamp;
pub mod timezone;
pub mod timezone_catalog;
pub mod timezone_editor;
pub mod work_calendar;

pub use context::{
    AppLanguage, ClockStyle, CustomTimeZone, TemporalContext, TemporalPreferences, Zone,
};
pub use holiday_catalog::HolidayCatalog;
pub use timezone_catalog::{resolve_cities, City, CityLookup, LoadError, TimezoneCatalog};

use crate::answer::Answer;
use crate::line::Context;

/// Runs the temporal lanes in Swift's dispatch order for a non-assignment
/// line. Returns None when no temporal lane owns the line.
pub fn evaluate(line: &str, context: &Context) -> Option<Answer> {
    early(line, context).or_else(|| late(line, context))
}

/// The lanes before the finance phrases in Swift's dispatch order.
pub fn early(line: &str, context: &Context) -> Option<Answer> {
    let default;
    let temporal = match context.temporal {
        Some(temporal) => temporal,
        None => {
            default = TemporalContext::default_from(context.today, context.format);
            &default
        }
    };
    match timezone::try_line(line, temporal) {
        timezone::Outcome::Result(answer) => return Some(answer),
        timezone::Outcome::Error(message) => return Some(Answer::error(message)),
        timezone::Outcome::NotMine => {}
    }
    if let Some(answer) = timespan::try_line(line) {
        return Some(answer);
    }
    if let Some(answer) = timecode::try_line(line) {
        return Some(answer);
    }
    if let Some(answer) = special_date::try_line(line, temporal) {
        return Some(answer);
    }
    match work_calendar::try_line(line, temporal) {
        work_calendar::Outcome::Result(answer) => return Some(answer),
        work_calendar::Outcome::Error(message) => return Some(Answer::error(message)),
        work_calendar::Outcome::NotMine => {}
    }
    None
}

/// The clock and timestamp lanes, which Swift runs after finance and before
/// the exact integer lane.
pub fn late(line: &str, context: &Context) -> Option<Answer> {
    let default;
    let temporal = match context.temporal {
        Some(temporal) => temporal,
        None => {
            default = TemporalContext::default_from(context.today, context.format);
            &default
        }
    };
    if let Some(answer) = clock::try_line(line, temporal) {
        return Some(answer);
    }
    if let Some(answer) = timestamp::try_line(line, temporal, context.format) {
        return Some(answer);
    }
    None
}
