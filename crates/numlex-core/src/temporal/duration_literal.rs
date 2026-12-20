//! The shared duration-chain parser behind `as timespan`, timecodes and
//! the work calendar.

use crate::text::{is_number, trim};
use crate::units::dims;

const TIME: crate::units::Dims = dims(0, 0, 1, 0, 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DurationComponent {
    Millisecond,
    Second,
    Minute,
    Hour,
    Day,
    Week,
}

impl DurationComponent {
    pub fn seconds(self) -> f64 {
        match self {
            DurationComponent::Millisecond => 1e-3,
            DurationComponent::Second => 1.0,
            DurationComponent::Minute => 60.0,
            DurationComponent::Hour => 3_600.0,
            DurationComponent::Day => 86_400.0,
            DurationComponent::Week => 604_800.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DurationComponent::Millisecond => "ms",
            DurationComponent::Second => "s",
            DurationComponent::Minute => "min",
            DurationComponent::Hour => "h",
            DurationComponent::Day => "day",
            DurationComponent::Week => "week",
        }
    }
}

const SPACED_ALIASES: &[(&str, DurationComponent)] = &[
    ("ms", DurationComponent::Millisecond),
    ("millisecond", DurationComponent::Millisecond),
    ("milliseconds", DurationComponent::Millisecond),
    ("s", DurationComponent::Second),
    ("sec", DurationComponent::Second),
    ("secs", DurationComponent::Second),
    ("second", DurationComponent::Second),
    ("seconds", DurationComponent::Second),
    ("min", DurationComponent::Minute),
    ("mins", DurationComponent::Minute),
    ("minute", DurationComponent::Minute),
    ("minutes", DurationComponent::Minute),
    ("h", DurationComponent::Hour),
    ("hr", DurationComponent::Hour),
    ("hrs", DurationComponent::Hour),
    ("hour", DurationComponent::Hour),
    ("hours", DurationComponent::Hour),
    ("day", DurationComponent::Day),
    ("days", DurationComponent::Day),
    ("week", DurationComponent::Week),
    ("weeks", DurationComponent::Week),
    ("wk", DurationComponent::Week),
    ("wks", DurationComponent::Week),
];

const GLUED_ALIASES: &[(&str, DurationComponent)] = &[
    ("ms", DurationComponent::Millisecond),
    ("millisecond", DurationComponent::Millisecond),
    ("milliseconds", DurationComponent::Millisecond),
    ("sec", DurationComponent::Second),
    ("secs", DurationComponent::Second),
    ("second", DurationComponent::Second),
    ("seconds", DurationComponent::Second),
    ("min", DurationComponent::Minute),
    ("mins", DurationComponent::Minute),
    ("minute", DurationComponent::Minute),
    ("minutes", DurationComponent::Minute),
    ("h", DurationComponent::Hour),
    ("hr", DurationComponent::Hour),
    ("hrs", DurationComponent::Hour),
    ("hour", DurationComponent::Hour),
    ("hours", DurationComponent::Hour),
    ("day", DurationComponent::Day),
    ("days", DurationComponent::Day),
    ("week", DurationComponent::Week),
    ("weeks", DurationComponent::Week),
    ("wk", DurationComponent::Week),
    ("wks", DurationComponent::Week),
];

fn char_at(text: &str, byte: usize) -> Option<char> {
    text.get(byte..)?.chars().next()
}

pub fn component_for_word(word: &str) -> Option<DurationComponent> {
    let lower = word.to_lowercase();
    SPACED_ALIASES
        .iter()
        .find(|(alias, _)| *alias == lower)
        .map(|(_, component)| *component)
}

/// The longest glued alias starting at byte `from`, ending at a component
/// boundary (the following character is not a letter).
pub fn glued_component(text: &str, from: usize) -> Option<(DurationComponent, usize)> {
    let rest = text.get(from..)?;
    let mut best: Option<(DurationComponent, usize)> = None;
    for (alias, component) in GLUED_ALIASES {
        if !rest.starts_with(alias) {
            continue;
        }
        let end = from + alias.len();
        if text.get(end..).and_then(|r| r.chars().next()).is_some_and(char::is_alphabetic) {
            continue;
        }
        if best.is_some_and(|(_, current)| current > end) {
            continue;
        }
        best = Some((*component, end));
    }
    best
}

/// The contextual glued component of a proven duration chain.
pub fn chain_glued_component(
    text: &str,
    from: usize,
    chain_has_component: bool,
) -> Option<(DurationComponent, usize)> {
    if let Some(hit) = glued_component(text, from) {
        return Some(hit);
    }
    if !chain_has_component {
        return None;
    }
    let c = char_at(text, from)?;
    let next = from + c.len_utf8();
    if text.get(next..).and_then(|r| r.chars().next()).is_some_and(char::is_alphabetic) {
        return None;
    }
    match c {
        'm' => Some((DurationComponent::Minute, next)),
        's' => Some((DurationComponent::Second, next)),
        _ => None,
    }
}

fn resolve_time_unit(word: &str) -> Option<f64> {
    let unit = crate::units::resolve_expression(word)?;
    (unit.is_linear() && unit.dims() == TIME).then(|| unit.to_base())
}

/// A whole-text time chain (`3h 5m 10s`, `1 h 45 min`, `1.5 yr`), fully
/// consumed. Returns total seconds and whether any component was glued.
pub fn parse_chain(raw: &str) -> Option<(f64, bool)> {
    let mut text = trim(raw);
    if text.is_empty() || text.chars().count() > 80 {
        return None;
    }
    let mut sign = 1.0;
    if let Some(rest) = text.strip_prefix('-') {
        sign = -1.0;
        text = trim(rest);
    } else if let Some(rest) = text.strip_prefix('+') {
        text = trim(rest);
    }
    if text.is_empty() {
        return None;
    }
    let mut i = 0usize;
    let mut seconds = 0.0;
    let mut any = false;
    let mut glued = false;
    while i < text.len() {
        while char_at(text, i) == Some(' ') {
            i += 1;
        }
        let Some(start_char) = char_at(text, i) else { break };
        if !(is_number(start_char) || start_char == '.') {
            return None;
        }
        let mut num_text = String::new();
        while let Some(c) = char_at(text, i) {
            if is_number(c) || c == '.' {
                num_text.push(c);
                i += c.len_utf8();
            } else {
                break;
            }
        }
        if num_text.is_empty() || num_text == "." {
            return None;
        }
        let value: f64 = num_text.parse().ok().filter(|v: &f64| v.is_finite())?;
        let mut unit_seconds: Option<f64> = None;
        let mut end = i;
        if char_at(text, i).is_some_and(char::is_alphabetic) {
            if let Some((component, glued_end)) = chain_glued_component(text, i, any) {
                unit_seconds = Some(component.seconds());
                end = glued_end;
                glued = true;
            } else {
                let mut word = String::new();
                let mut word_end = i;
                while let Some(c) = char_at(text, word_end) {
                    if c.is_alphabetic() {
                        word.push(c);
                        word_end += c.len_utf8();
                    } else {
                        break;
                    }
                }
                if word.chars().count() >= 2 {
                    if let Some(seconds_per) = resolve_time_unit(&word) {
                        unit_seconds = Some(seconds_per);
                        end = word_end;
                        glued = true;
                    }
                }
            }
        }
        if unit_seconds.is_none() {
            while char_at(text, i) == Some(' ') {
                i += 1;
            }
            let mut word = String::new();
            let mut word_end = i;
            while let Some(c) = char_at(text, word_end) {
                if c.is_alphabetic() {
                    word.push(c);
                    word_end += c.len_utf8();
                } else {
                    break;
                }
            }
            if let Some(seconds_per) = resolve_time_unit(&word) {
                unit_seconds = Some(seconds_per);
                end = word_end;
            }
        }
        let seconds_per_unit = unit_seconds?;
        seconds += value * seconds_per_unit;
        if !seconds.is_finite() {
            return None;
        }
        any = true;
        i = end;
    }
    any.then_some((sign * seconds, glued))
}
