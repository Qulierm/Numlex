//! `days until <holiday>` and the small named-date catalog.

use crate::answer::Answer;
use crate::dates::Date;
use crate::temporal::TemporalContext;
use crate::text::trim;

fn canonical_name(raw: &str) -> Option<&'static str> {
    let key = raw.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    match key.as_str() {
        "christmas" | "christmas day" | "xmas" => Some("christmas"),
        "easter" | "easter sunday" | "easter day" => Some("easter"),
        _ => None,
    }
}

pub fn easter(year: i64) -> Option<(i64, i64)> {
    crate::dates::easter(year).map(|date| (date.month, date.day))
}

pub fn day_named(raw: &str, year: i64) -> Option<Date> {
    match canonical_name(raw)? {
        "christmas" => Some(Date::new(year, 12, 25)),
        "easter" => {
            let (month, day) = easter(year)?;
            Some(Date::new(year, month, day))
        }
        _ => None,
    }
}

fn days_until(named: &str, temporal: &TemporalContext) -> Option<i64> {
    let (year, month, day) = temporal.today_local();
    let this_year = day_named(named, year)?;
    let target = if (this_year.month, this_year.day) > (month, day) {
        this_year
    } else {
        day_named(named, year + 1)?
    };
    let start = chrono::NaiveDate::from_ymd_opt(year as i32, month as u32, day as u32)?;
    let end = chrono::NaiveDate::from_ymd_opt(
        target.year as i32,
        target.month as u32,
        target.day as u32,
    )?;
    Some((end - start).num_days())
}

pub fn try_line(line: &str, temporal: &TemporalContext) -> Option<Answer> {
    let trimmed = trim(line);
    if trimmed.is_empty() || trimmed.chars().count() > 80 {
        return None;
    }
    let lower = trimmed.to_lowercase();
    for prefix in ["days until ", "days to ", "days till ", "days before "] {
        if !lower.starts_with(prefix) {
            continue;
        }
        let name = trim(&trimmed[prefix.len()..]);
        if name.is_empty() {
            return Some(Answer::error("Unknown holiday"));
        }
        let Some(days) = days_until(name, temporal) else {
            return Some(Answer::error("Unknown holiday"));
        };
        return Some(Answer::Number {
            value: days as f64,
            unit: Some("days".into()),
            kind: crate::number::NumericKind::Plain,
            fraction: None,
        });
    }
    None
}
