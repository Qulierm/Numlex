//! Clock / laptime lane.

use crate::answer::Answer;
use crate::number::NumericKind;
use crate::temporal::context::swift_int;
use crate::temporal::duration_literal::{component_for_word, glued_component, DurationComponent};
use crate::temporal::display;
use crate::temporal::TemporalContext;
use crate::text::{is_number, trim};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClockValue {
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub has_seconds: bool,
    pub is_twelve_hour: bool,
}

fn contains_whitespace_trim(s: &str) -> &str {
    trim(s)
}

/// The AM/PM marker of a clock text (case-insensitive, glued or spaced).
pub fn has_pm_marker(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.ends_with("pm") || lower.ends_with("p.m.")
}

fn strip_ampm(text: &str) -> Option<(String, &'static str)> {
    let lower = text.to_lowercase();
    for suffix in ["a.m.", "p.m.", "am", "pm"] {
        if !lower.ends_with(suffix) {
            continue;
        }
        let cut = text.len().checked_sub(suffix.len())?;
        if !text.is_char_boundary(cut) {
            continue;
        }
        let mut body = text[..cut].to_owned();
        while body.ends_with(' ') {
            body.pop();
        }
        return Some((body, suffix));
    }
    None
}

/// A strict clock: `h:mm`, `h:mm:ss`, optionally followed by am/pm.
pub fn parse_clock(text: &str) -> Option<ClockValue> {
    let mut body = text.to_owned();
    let mut twelve = false;
    if let Some((stripped, _marker)) = strip_ampm(text) {
        body = stripped;
        twelve = true;
    }
    let parts: Vec<&str> = body.split(':').collect();
    if parts.len() == 1 {
        if !twelve {
            return None;
        }
        let hour = swift_int(parts[0])?;
        if !(1..=12).contains(&hour) {
            return None;
        }
        let h = hour % 12 + if has_pm_marker(text) { 12 } else { 0 };
        return Some(ClockValue { hour: h, minute: 0, second: 0, has_seconds: false, is_twelve_hour: true });
    }
    if parts.len() != 2 && parts.len() != 3 {
        return None;
    }
    for p in &parts {
        if p.is_empty() || !p.chars().all(is_number) {
            return None;
        }
    }
    let hour = swift_int(parts[0])?;
    let minute = swift_int(parts[1])?;
    let second = if parts.len() == 3 { swift_int(parts[2])? } else { 0 };
    if !(0..=59).contains(&minute) || !(0..=59).contains(&second) {
        return None;
    }
    if twelve {
        if !(1..=12).contains(&hour) {
            return None;
        }
        let is_pm = has_pm_marker(text);
        let h = hour % 12 + if is_pm { 12 } else { 0 };
        return Some(ClockValue {
            hour: h,
            minute,
            second,
            has_seconds: parts.len() == 3,
            is_twelve_hour: true,
        });
    }
    if !(0..=23).contains(&hour) {
        return None;
    }
    Some(ClockValue {
        hour,
        minute,
        second,
        has_seconds: parts.len() == 3,
        is_twelve_hour: false,
    })
}

/// A strict elapsed value: exactly three colon fields, no am/pm.
pub fn parse_laptime(text: &str) -> Option<(f64, String)> {
    let parts: Vec<&str> = text.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let hours = swift_int(parts[0])?;
    let minutes = swift_int(parts[1])?;
    if !(0..=59).contains(&minutes) {
        return None;
    }
    let sec_text = parts[2];
    let pieces: Vec<&str> = sec_text.split('.').collect();
    if pieces.len() > 2 {
        return None;
    }
    let secs = swift_int(pieces[0])?;
    if !(0..=59).contains(&secs) {
        return None;
    }
    let mut fraction = 0.0;
    if pieces.len() == 2 {
        let digits = pieces[1];
        if digits.is_empty()
            || !digits.chars().all(is_number)
            || digits.chars().count() > 3
        {
            return None;
        }
        fraction = format!("0.{digits}").parse::<f64>().unwrap_or(0.0);
    }
    if hours < 0 {
        return None;
    }
    let total = hours as f64 * 3600.0 + minutes as f64 * 60.0 + secs as f64 + fraction;
    Some((total, text.to_owned()))
}

/// The clock reading of one operand: an explicitly 12-hour value or an
/// `h:mm` pair. A bare 3-field 24-hour value is an elapsed value.
pub fn parse_clock_operand(text: &str) -> Option<ClockValue> {
    let clock = parse_clock(text)?;
    if clock.is_twelve_hour {
        return Some(clock);
    }
    let body = strip_ampm(text).map(|(b, _)| b).unwrap_or_else(|| text.to_owned());
    (body.split(':').count() == 2).then_some(clock)
}

fn impossible_clock(text: &str) -> Option<&'static str> {
    let body = strip_ampm(text).map(|(b, _)| b).unwrap_or_else(|| text.to_owned());
    let parts: Vec<&str> = body.split(':').collect();
    if parts.len() != 2 && parts.len() != 3 {
        return None;
    }
    if !parts.iter().all(|p| !p.is_empty() && p.chars().all(is_number)) {
        return None;
    }
    let hour = swift_int(parts[0])?;
    let minute = swift_int(parts[1])?;
    if !(0..=59).contains(&minute) {
        return None;
    }
    if parts.len() == 3 {
        let second = swift_int(parts[2])?;
        if !(0..=59).contains(&second) {
            return None;
        }
    }
    (hour > 23).then_some("Invalid clock value")
}

/// A duration phrase: `2 hours 15 minutes`, `3h 25m`, `45 min`, `90 s`.
pub fn parse_duration(text: &str) -> Option<f64> {
    let trimmed = trim(text);
    if trimmed.is_empty() || trimmed.chars().count() > 80 {
        return None;
    }
    let mut i = 0usize;
    let mut total = 0.0;
    let mut found = false;
    while i < trimmed.len() {
        while trimmed.get(i..).is_some_and(|rest| rest.starts_with(' ')) {
            i += 1;
        }
        let c = trimmed.get(i..)?.chars().next()?;
        if !(is_number(c) || c == '.') {
            return None;
        }
        let mut num_text = String::new();
        while let Some(ch) = trimmed.get(i..).and_then(|rest| rest.chars().next()) {
            if is_number(ch) || ch == '.' {
                num_text.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
        }
        let value: f64 = num_text.parse().ok().filter(|v: &f64| v.is_finite())?;
        let mut component: Option<DurationComponent> = None;
        let mut consumed = i;
        if trimmed.get(i..).and_then(|r| r.chars().next()).is_some_and(char::is_alphabetic) {
            if let Some((c, end)) = glued_component(trimmed, i) {
                component = Some(c);
                consumed = end;
            }
        }
        if component.is_none() {
            while trimmed.get(i..).is_some_and(|rest| rest.starts_with(' ')) {
                i += 1;
            }
            let mut word = String::new();
            let mut end = i;
            while let Some(ch) = trimmed.get(end..).and_then(|r| r.chars().next()) {
                if ch.is_alphabetic() {
                    word.push(ch);
                    end += ch.len_utf8();
                } else {
                    break;
                }
            }
            if let Some(c) = component_for_word(&word) {
                component = Some(c);
                consumed = end;
            }
        }
        let component = component?;
        total += value * component.seconds();
        found = true;
        i = consumed;
    }
    found.then_some(total)
}

/// Whole days crossed by an offset, or None past ten thousand years.
fn day_carry(days: f64) -> Option<i32> {
    if !days.is_finite() || days.abs() > 3_652_425.0 {
        return None;
    }
    Some(days.floor() as i32)
}

fn clock_result(adding_seconds: f64, clock: ClockValue) -> Answer {
    let base = (clock.hour * 3600 + clock.minute * 60 + clock.second) as f64 + adding_seconds;
    let Some(carry) = day_carry(base / 86_400.0) else {
        return Answer::error("Invalid clock value");
    };
    let modulus = base - f64::from(carry) * 86_400.0;
    let hour = (modulus / 3600.0) as i64;
    let minute = ((modulus % 3600.0) / 60.0) as i64;
    let second = (modulus % 60.0) as i64;
    let carries_seconds = (adding_seconds % 60.0).abs() > 1e-9;
    Answer::Clock {
        hour,
        minute,
        second,
        has_seconds: clock.has_seconds || carries_seconds,
        day_offset: carry,
    }
}

fn split_binary(line: &str) -> Option<(String, String, bool)> {
    let chars: Vec<char> = line.chars().collect();
    let mut index: Option<usize> = None;
    let mut negative = false;
    let mut i = chars.len().saturating_sub(1);
    while i > 0 {
        let c = chars[i];
        if c == '+' || c == '-' {
            let mut j = i + 1;
            while j < chars.len() && chars[j] == ' ' {
                j += 1;
            }
            if j < chars.len() && is_number(chars[j]) {
                index = Some(i);
                negative = c == '-';
                break;
            }
        }
        i = i.saturating_sub(1);
    }
    let at = index?;
    let left: String = chars[..at].iter().collect();
    let right: String = chars[at + 1..].iter().collect();
    if trim(&left).is_empty() {
        return None;
    }
    Some((left, right, negative))
}

pub fn try_line(line: &str, temporal: &TemporalContext) -> Option<Answer> {
    let trimmed = trim(line);
    if trimmed.is_empty() || trimmed.chars().count() > 120 {
        return None;
    }
    if let Some(answer) = bridge_shape(trimmed) {
        return Some(answer);
    }
    if let Some(answer) = now_shape(trimmed, temporal) {
        return Some(answer);
    }
    if let Some(answer) = interval_shape(trimmed) {
        return Some(answer);
    }
    if let Some(answer) = arithmetic_shape(trimmed) {
        return Some(answer);
    }
    if let Some(clock) = parse_clock(trimmed) {
        if clock.is_twelve_hour {
            return Some(Answer::Clock {
                hour: clock.hour,
                minute: clock.minute,
                second: clock.second,
                has_seconds: clock.has_seconds,
                day_offset: 0,
            });
        }
    }
    if let Some(message) = impossible_clock(trimmed) {
        return Some(Answer::error(message));
    }
    None
}

fn bridge_shape(line: &str) -> Option<Answer> {
    let range = line.rfind(" as ")?;
    let body = trim(&line[..range]);
    let target = trim(&line[range + 4..]);
    if !target.eq_ignore_ascii_case("laptime") && !target.eq_ignore_ascii_case("elapsed") {
        return None;
    }
    if let Some(clock) = parse_clock_operand(body) {
        let day = (clock.hour * 3600 + clock.minute * 60 + clock.second) as f64;
        return Some(Answer::Laptime { seconds: day });
    }
    if let Some((seconds, _)) = parse_laptime(body) {
        return Some(Answer::Laptime { seconds });
    }
    if let Some(duration) = parse_duration(body) {
        return Some(Answer::Laptime { seconds: duration });
    }
    None
}

fn now_shape(line: &str, temporal: &TemporalContext) -> Option<Answer> {
    let lower = line.to_lowercase();
    if !(lower == "now"
        || lower.starts_with("now ")
        || lower.starts_with("now+")
        || lower.starts_with("now-"))
    {
        return None;
    }
    let rest = trim(&line[3..]);
    let mut added = 0.0;
    if !rest.is_empty() {
        let mut body = rest.to_owned();
        let mut sign = 1.0;
        if let Some(stripped) = body.strip_prefix('+') {
            body = trim(stripped).to_owned();
        } else if let Some(stripped) = body.strip_prefix('-') {
            sign = -1.0;
            body = trim(stripped).to_owned();
        }
        let d = parse_duration(&body)?;
        added = d * sign;
    }
    let local = temporal.time_zone.local_datetime(temporal.now);
    use chrono::Timelike;
    let base_minutes = i64::from(local.hour()) * 60 + i64::from(local.minute());
    let base_seconds = i64::from(local.second());
    let total_minutes = base_minutes as f64 + added / 60.0;
    let Some(carry) = day_carry(total_minutes / 1440.0) else {
        return Some(Answer::error("Invalid clock value"));
    };
    let wall_minutes = (total_minutes - f64::from(carry) * 1440.0) as i64;
    let has_seconds = (added.round() % 60.0) != 0.0 || base_seconds != 0;
    Some(Answer::Clock {
        hour: wall_minutes / 60,
        minute: wall_minutes % 60,
        second: base_seconds,
        has_seconds,
        day_offset: carry,
    })
}

fn interval_shape(line: &str) -> Option<Answer> {
    let range = line.rfind(" to ")?;
    let left = &line[..range];
    let right = &line[range + 4..];
    let a = parse_clock_operand(trim(left))?;
    let b = parse_clock_operand(trim(right))?;
    let start_minutes = a.hour * 60 + a.minute;
    let end_minutes = b.hour * 60 + b.minute;
    let mut delta = end_minutes - start_minutes;
    if delta < 0 {
        delta += 1440;
    }
    let seconds = (delta * 60) as f64 + (b.second - a.second) as f64;
    if seconds < 0.0 {
        return Some(Answer::error("Invalid clock interval"));
    }
    Some(Answer::Number {
        value: seconds,
        unit: Some("s".into()),
        kind: NumericKind::Duration,
        fraction: None,
    })
}

fn arithmetic_shape(line: &str) -> Option<Answer> {
    let (left_raw, right_raw, negative) = split_binary(line)?;
    let left = trim(&left_raw);
    let right = trim(&right_raw);
    let left_clock = parse_clock_operand(left);
    let right_clock = parse_clock_operand(right);
    let left_lap = parse_laptime(left).map(|(seconds, _)| seconds);
    let right_lap = parse_laptime(right).map(|(seconds, _)| seconds);
    let left_duration =
        if left_clock.is_none() && left_lap.is_none() { parse_duration(left) } else { None };
    let right_duration = parse_duration(right);

    if left_clock.is_some() && right_clock.is_some() {
        return Some(Answer::error("Clock values cannot be combined directly"));
    }
    if let (Some(clock), Some(duration)) = (left_clock, right_duration) {
        let signed = if negative { -duration } else { duration };
        return Some(clock_result(signed, clock));
    }
    if let (Some(duration), Some(clock)) = (left_duration, right_clock) {
        return Some(clock_result(if negative { -duration } else { duration }, clock));
    }
    if let (Some(a), Some(b)) = (left_lap, right_lap) {
        let value = if negative { a - b } else { a + b };
        if !value.is_finite() {
            return Some(Answer::error("Invalid laptime"));
        }
        return Some(Answer::Laptime { seconds: value });
    }
    if let (Some(a), Some(d)) = (left_lap, right_duration) {
        let value = if negative { a - d } else { a + d };
        return Some(Answer::Laptime { seconds: value });
    }
    None
}

/// Exposed for display tests.
pub fn clock_text_text(style: crate::temporal::ClockStyle, clock: ClockValue, day_offset: i32) -> String {
    display::clock_text(style, clock.hour, clock.minute, clock.second, clock.has_seconds, day_offset)
}

#[allow(dead_code)]
fn _trim_helper(s: &str) -> &str {
    contains_whitespace_trim(s)
}
