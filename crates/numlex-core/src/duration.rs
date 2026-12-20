//! Compound durations: `1 h 30 min`, `2h30m`.

use crate::units::{dims, Dims, Presentation, Quantity, Unit, UnitContext};

pub const TIME: Dims = dims(0, 0, 1, 0, 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Millisecond,
    Second,
    Minute,
    Hour,
    Day,
    Week,
}

#[rustfmt::skip]
const WORDS: &[(Part, &[&str])] = &[
    (Part::Millisecond, &["ms", "millisecond", "milliseconds"]),
    (Part::Second, &["s", "sec", "secs", "second", "seconds"]),
    (Part::Minute, &["min", "mins", "minute", "minutes"]),
    (Part::Hour, &["h", "hr", "hrs", "hour", "hours"]),
    (Part::Day, &["day", "days"]),
    (Part::Week, &["week", "weeks", "wk", "wks"]),
];

impl Part {
    pub fn named(word: &str) -> Option<Part> {
        let word = word.to_lowercase();
        WORDS.iter().find(|(_, words)| words.contains(&word.as_str())).map(|(part, _)| *part)
    }

    pub fn label(self) -> &'static str {
        match self {
            Part::Millisecond => "ms",
            Part::Second => "s",
            Part::Minute => "min",
            Part::Hour => "h",
            Part::Day => "day",
            Part::Week => "week",
        }
    }

    pub fn seconds(self) -> f64 {
        match self {
            Part::Millisecond => 1e-3,
            Part::Second => 1.0,
            Part::Minute => 60.0,
            Part::Hour => 3_600.0,
            Part::Day => 86_400.0,
            Part::Week => 604_800.0,
        }
    }

    /// The unit itself, unless a custom one took its label.
    pub fn unit(self, units: &UnitContext) -> Option<Unit> {
        let seconds = self.seconds();
        let same = |u: &Unit| (u.to_base() - seconds).abs() <= (seconds * 1e-9).max(1e-12);
        units.resolve_label(self.label()).filter(|u| u.is_linear() && u.dims() == TIME && same(u))
    }

    /// A part glued to its number and its length in bytes. `m` and `s` alone
    /// are metres and an unclear letter until an earlier part sets the scene.
    pub fn glued(text: &str, in_chain: bool) -> Option<(Part, usize)> {
        let length = text.find(|c: char| !c.is_alphabetic()).unwrap_or(text.len());
        match &text[..length] {
            "m" if in_chain => Some((Part::Minute, 1)),
            "s" if in_chain => Some((Part::Second, 1)),
            "s" => None,
            word => WORDS
                .iter()
                .find(|(_, words)| words.contains(&word))
                .map(|(part, _)| (*part, length)),
        }
    }
}

/// One quantity in its largest part. A single part counts only when it was
/// glued: `90 min` stays an ordinary quantity.
pub fn quantity(parts: &[(f64, Part)], is_glued: bool, units: &UnitContext) -> Option<Quantity> {
    let largest = parts.iter().map(|(_, part)| *part).max()?;
    if parts.len() < 2 && !is_glued {
        return None;
    }
    let seconds: f64 = parts.iter().map(|(value, part)| value * part.seconds()).sum();
    let value = seconds / largest.seconds();
    let unit = largest.unit(units)?;
    value.is_finite().then_some(Quantity { value, unit, presentation: Presentation::Duration })
}

pub fn is_duration_unit(label: &str) -> bool {
    Part::named(label).is_some()
}

/// The largest part can push the seconds into the 16th digit, so a duration
/// keeps ten decimals instead of fifteen digits.
pub fn round(value: f64) -> f64 {
    if (1e-9..1e15).contains(&value.abs()) {
        format!("{value:.10}").parse().unwrap_or(value)
    } else {
        value
    }
}
