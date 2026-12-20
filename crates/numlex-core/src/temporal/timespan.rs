//! The explicit `as timespan` suffix lane.

use crate::answer::Answer;
use crate::number::NumericKind;
use crate::temporal::clock::{parse_clock_operand, parse_laptime};
use crate::temporal::duration_literal::parse_chain;
use crate::text::trim;

pub fn try_line(line: &str) -> Option<Answer> {
    let trimmed = trim(line);
    if trimmed.is_empty() || trimmed.chars().count() > 120 {
        return None;
    }
    let lower = trimmed.to_lowercase();
    if !lower.ends_with(" as timespan") {
        return None;
    }
    let body = trim(&trimmed[..trimmed.len() - " as timespan".len()]);
    if body.is_empty() {
        return None;
    }
    if let Some((seconds, _glued)) = parse_chain(body) {
        return Some(Answer::Number {
            value: seconds,
            unit: Some("s".into()),
            kind: NumericKind::Timespan,
            fraction: None,
        });
    }
    if let Some((seconds, _)) = parse_laptime(body) {
        return Some(Answer::Number {
            value: seconds,
            unit: Some("s".into()),
            kind: NumericKind::Timespan,
            fraction: None,
        });
    }
    if let Some(clock) = parse_clock_operand(body) {
        let seconds = (clock.hour * 3600 + clock.minute * 60 + clock.second) as f64;
        return Some(Answer::Number {
            value: seconds,
            unit: Some("s".into()),
            kind: NumericKind::Timespan,
            fraction: None,
        });
    }
    if body.chars().any(crate::text::is_number) {
        return Some(Answer::invalid());
    }
    None
}
