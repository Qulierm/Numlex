//! Work-calendar lane: workdays, work hours and the workday rate.

use crate::answer::Answer;
use crate::currency::MARKERS;
use crate::dates::{self, Date};
use crate::number::NumericKind;
use crate::temporal::context::{swift_int, TemporalContext};
use crate::temporal::duration_literal::parse_chain;
use crate::temporal::holiday_catalog::HolidayCatalog;
use crate::text::{is_number, trim};
use chrono::{Datelike, NaiveDate, Weekday};
use std::fmt;

pub const COUNT_ALIASES: &[&str] = &[
    "business days",
    "business day",
    "work days",
    "work day",
    "workdays",
    "workday",
    "weekdays",
    "weekday",
];
const WEEK_ALIASES: &[&str] = &["weeks", "week", "wks", "wk"];

pub const WORKDAYS_PER_WEEK: f64 = 5.0;

#[derive(Debug, Clone, PartialEq)]
pub enum WorkCalendarError {
    UnsupportedRegion(String),
    UnsupportedYear(String, i32),
    InvalidRange,
}

impl fmt::Display for WorkCalendarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WorkCalendarError::UnsupportedRegion(region) => {
                write!(f, "Unsupported holiday region: {region}")
            }
            WorkCalendarError::UnsupportedYear(region, year) => {
                write!(f, "No holiday calendar for {region} {year}")
            }
            WorkCalendarError::InvalidRange => write!(f, "Invalid date range"),
        }
    }
}

impl std::error::Error for WorkCalendarError {}

pub fn is_weekday(date: NaiveDate) -> bool {
    matches!(
        date.weekday(),
        Weekday::Mon | Weekday::Tue | Weekday::Wed | Weekday::Thu | Weekday::Fri
    )
}

pub fn is_holiday(
    date: NaiveDate,
    country: Option<&str>,
    catalog: Option<&HolidayCatalog>,
) -> Result<bool, WorkCalendarError> {
    let Some(country) = country else { return Ok(false) };
    if country.is_empty() {
        return Ok(false);
    }
    let Some(catalog) = catalog else {
        return Err(WorkCalendarError::UnsupportedRegion(country.to_owned()));
    };
    if !catalog.is_supported(country) {
        return Err(WorkCalendarError::UnsupportedRegion(country.to_owned()));
    }
    let year = date.year();
    if !catalog.supports(country, year) {
        return Err(WorkCalendarError::UnsupportedYear(country.to_owned(), year));
    }
    Ok(catalog.is_holiday(country, year, date.month() as i32, date.day() as i32))
}

pub fn workdays_between(
    start: NaiveDate,
    end: NaiveDate,
    country: Option<&str>,
    catalog: Option<&HolidayCatalog>,
) -> Result<i64, WorkCalendarError> {
    if start >= end {
        return Err(WorkCalendarError::InvalidRange);
    }
    let mut count = 0i64;
    let mut cursor = start;
    while cursor < end {
        let Some(next) = cursor.succ_opt() else {
            return Err(WorkCalendarError::InvalidRange);
        };
        cursor = next;
        if is_weekday(cursor) && !is_holiday(cursor, country, catalog)? {
            count += 1;
        }
    }
    Ok(count)
}

pub fn add_workdays(
    count: i64,
    date: NaiveDate,
    country: Option<&str>,
    catalog: Option<&HolidayCatalog>,
) -> Result<NaiveDate, WorkCalendarError> {
    if count == 0 {
        return Ok(date);
    }
    let step = if count > 0 { 1 } else { -1 };
    let mut remaining = count.abs();
    let mut cursor = date;
    let mut guard = 0usize;
    while remaining > 0 {
        guard += 1;
        if guard >= 100_000 {
            return Err(WorkCalendarError::InvalidRange);
        }
        cursor = if step > 0 {
            cursor.succ_opt().ok_or(WorkCalendarError::InvalidRange)?
        } else {
            cursor.pred_opt().ok_or(WorkCalendarError::InvalidRange)?
        };
        if is_weekday(cursor) && !is_holiday(cursor, country, catalog)? {
            remaining -= 1;
        }
    }
    Ok(cursor)
}

/// The resolved holiday country: explicit `holidayRegion`, else the
/// number context's region for `automatic`.
pub fn resolved_country(temporal: &TemporalContext) -> Option<String> {
    let region = &temporal.preferences.holiday_region;
    if region != "automatic" {
        return Some(region.to_uppercase());
    }
    temporal.locale_region.as_ref().map(|r| r.to_uppercase())
}

pub enum Outcome {
    Result(Answer),
    Error(String),
    NotMine,
}

pub fn try_line(line: &str, temporal: &TemporalContext) -> Outcome {
    let trimmed = trim(line);
    if trimmed.is_empty() || trimmed.chars().count() > 140 {
        return Outcome::NotMine;
    }
    let lower = trimmed.to_lowercase();
    if !(lower.contains("workday")
        || lower.contains("work day")
        || lower.contains("business day")
        || lower.contains("weekday")
        || lower.contains("work hour"))
    {
        return Outcome::NotMine;
    }
    if let Some(outcome) = money_rate(trimmed) {
        return outcome;
    }
    if let Some(outcome) = date_arithmetic(trimmed, temporal) {
        return outcome;
    }
    if let Some(outcome) = duration_conversion(trimmed, temporal) {
        return outcome;
    }
    if let Some(outcome) = work_hours(trimmed, temporal) {
        return outcome;
    }
    if let Some(outcome) = date_range(trimmed, temporal) {
        return outcome;
    }
    if let Some(outcome) = generic_weeks(trimmed) {
        return outcome;
    }
    Outcome::NotMine
}

fn money_rate(line: &str) -> Option<Outcome> {
    let mut found: Option<(&str, &str)> = None;
    for (marker, code) in MARKERS {
        if line.starts_with(marker) {
            found = Some((marker, code));
            break;
        }
    }
    let (marker, code) = found?;
    let mut rest = &line[marker.len()..];
    let mut number_text = String::new();
    for c in rest.chars() {
        if is_number(c) || c == '.' || c == ',' {
            number_text.push(c);
        } else {
            break;
        }
    }
    rest = trim(&rest[number_text.len()..]);
    if number_text.is_empty() {
        return Some(Outcome::Error("Invalid work rate".into()));
    }
    let Some(amount) = number_text
        .replace(',', "")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
    else {
        return Some(Outcome::Error("Invalid work rate".into()));
    };
    let mut rest_owned;
    if let Some(after) = rest.strip_prefix('/') {
        rest_owned = format!("/{}", trim(after));
    } else {
        rest_owned = rest.to_owned();
    }
    let lowered = rest_owned.to_lowercase();
    let mut consumed_per = false;
    for per in [
        "/workday",
        "/workdays",
        "per workday",
        "per workdays",
        "/work day",
        "/work days",
        "per work day",
        "per work days",
    ] {
        if lowered.starts_with(per) {
            rest_owned = trim(&rest_owned[per.len()..]).to_owned();
            consumed_per = true;
            break;
        }
    }
    if !consumed_per {
        return None;
    }
    let Some((_, right, op)) = split_binary_money(&rest_owned) else {
        return Some(Outcome::Error("Invalid work rate".into()));
    };
    if op != '×' && op != '*' {
        return Some(Outcome::Error("Invalid work rate".into()));
    }
    let right = trim(&right);
    let Some((count, unit)) = parse_count_maybe(right) else {
        return Some(Outcome::Error("Invalid work rate".into()));
    };
    let workdays = if WEEK_ALIASES.contains(&unit) {
        count * WORKDAYS_PER_WEEK
    } else if COUNT_ALIASES.contains(&unit) {
        count
    } else {
        return Some(Outcome::Error("Invalid work rate".into()));
    };
    let value = amount * workdays;
    if !value.is_finite() {
        return Some(Outcome::Error("Invalid work rate".into()));
    }
    Some(Outcome::Result(Answer::Money { value, code: (*code).to_owned() }))
}

fn split_binary_money(line: &str) -> Option<(String, String, char)> {
    let chars: Vec<char> = line.chars().collect();
    for i in (0..chars.len()).rev() {
        let c = chars[i];
        if c == '×' || c == '*' {
            let left: String = chars[..i].iter().collect();
            let right: String = chars[i + 1..].iter().collect();
            return Some((left, right, c));
        }
    }
    None
}

fn split_plus_minus(line: &str) -> Option<(String, String, bool)> {
    let chars: Vec<char> = line.chars().collect();
    let mut i = chars.len() as isize - 1;
    while i > 0 {
        let index = i as usize;
        let c = chars[index];
        if c == '+' || c == '-' {
            let mut j = index + 1;
            while j < chars.len() && chars[j] == ' ' {
                j += 1;
            }
            if j < chars.len() && is_number(chars[j]) {
                let left: String = chars[..index].iter().collect();
                let right: String = chars[index + 1..].iter().collect();
                if trim(&left).is_empty() {
                    return None;
                }
                return Some((left, right, c == '-'));
            }
        }
        i -= 1;
    }
    None
}

fn parse_date(text: &str, temporal: &TemporalContext) -> Option<(NaiveDate, bool)> {
    let today = temporal.today_date();
    match dates::evaluate(text, today) {
        Some(Ok(answer)) => {
            let date = NaiveDate::from_ymd_opt(
                answer.date.year as i32,
                answer.date.month as u32,
                answer.date.day as u32,
            )?;
            Some((date, answer.show_year))
        }
        _ => None,
    }
}

fn date_arithmetic(line: &str, temporal: &TemporalContext) -> Option<Outcome> {
    let (left, right, negative) = split_plus_minus(line)?;
    let right = trim(&right);
    let (count, unit) = parse_count_maybe(right)?;
    if !COUNT_ALIASES.contains(&unit) {
        return None;
    }
    if (count - count.round()).abs() >= 1e-9 || count.abs() > 100_000.0 {
        return Some(Outcome::Error("Invalid workday count".into()));
    }
    let (date, explicit_year) = parse_date(&left, temporal)?;
    let country = resolved_country(temporal);
    let catalog = HolidayCatalog::shared();
    let signed = if negative { -(count.round() as i64) } else { count.round() as i64 };
    match add_workdays(signed, date, country.as_deref(), catalog) {
        Ok(target) => Some(Outcome::Result(Answer::Date {
            date: Date::new(
                i64::from(target.year()),
                i64::from(target.month()),
                i64::from(target.day()),
            ),
            show_year: explicit_year || target.year() != date.year(),
        })),
        Err(error) => Some(Outcome::Error(error.to_string())),
    }
}

fn duration_conversion(line: &str, temporal: &TemporalContext) -> Option<Outcome> {
    let lower = line.to_lowercase();
    for suffix in [
        " in workdays",
        " in work days",
        " in business days",
        " in weekday",
        " in weekdays",
        " to workdays",
    ] {
        if !lower.ends_with(suffix) {
            continue;
        }
        let left = trim(&line[..line.len() - suffix.len()]);
        if left.is_empty() {
            return None;
        }
        let Some((seconds, _)) = parse_chain(left) else {
            return None;
        };
        let hours = seconds / 3600.0;
        let per_day = temporal.preferences.hours_per_workday;
        if !(per_day > 0.0) || !hours.is_finite() {
            return Some(Outcome::Error("Invalid workday conversion".into()));
        }
        return Some(Outcome::Result(Answer::Number {
            value: hours / per_day,
            unit: Some("workdays".into()),
            kind: NumericKind::Plain,
            fraction: None,
        }));
    }
    None
}

fn parse_month(text: &str, temporal: &TemporalContext) -> Option<(NaiveDate, NaiveDate)> {
    let tokens: Vec<&str> = text.split(' ').filter(|t| !t.is_empty()).collect();
    let first = *tokens.first()?;
    let month = dates::month_named(first)?;
    let mut year = temporal.today_local().0;
    if tokens.len() > 1 {
        if let Some(explicit) = swift_int(tokens[1]) {
            if tokens[1].chars().count() == 4 {
                year = explicit;
            }
        }
    }
    if !(1..=9999).contains(&year) {
        return None;
    }
    let first_day = NaiveDate::from_ymd_opt(year as i32, month as u32, 1)?;
    let last_day = NaiveDate::from_ymd_opt(
        year as i32,
        month as u32,
        dates::days_in_month(year, month) as u32,
    )?;
    Some((first_day, last_day))
}

fn hours_result(start: NaiveDate, end: NaiveDate, temporal: &TemporalContext) -> Outcome {
    let country = resolved_country(temporal);
    let catalog = HolidayCatalog::shared();
    match workdays_between(start, end, country.as_deref(), catalog) {
        Ok(days) => Outcome::Result(Answer::Number {
            value: days as f64 * temporal.preferences.hours_per_workday,
            unit: Some("h".into()),
            kind: NumericKind::Plain,
            fraction: None,
        }),
        Err(error) => Outcome::Error(error.to_string()),
    }
}

fn split_range<'a>(text: &'a str, separator: &str) -> Option<(&'a str, &'a str)> {
    let range = text.rfind(separator)?;
    let left = trim(&text[..range]);
    let right = trim(&text[range + separator.len()..]);
    if left.is_empty() || right.is_empty() {
        return None;
    }
    Some((left, right))
}

fn work_hours(line: &str, temporal: &TemporalContext) -> Option<Outcome> {
    let lower = line.to_lowercase();
    if lower.starts_with("work hours in ") {
        let body = &line["work hours in ".len()..];
        let Some((first, last)) = parse_month(body, temporal) else {
            return Some(Outcome::Error("Invalid work hours range".into()));
        };
        let start = first.pred_opt().unwrap_or(first);
        return Some(hours_result(start, last, temporal));
    }
    let mut body: Option<&str> = None;
    for prefix in ["work hours between ", "work hours from "] {
        if lower.starts_with(prefix) {
            body = Some(&line[prefix.len()..]);
            break;
        }
    }
    let range_text = body?;
    let separator = if lower.starts_with("work hours between ") { " and " } else { " to " };
    let Some(range) = split_range(range_text, separator) else {
        return Some(Outcome::Error("Invalid work hours range".into()));
    };
    let (Some((start, _)), Some((end, _))) =
        (parse_date(range.0, temporal), parse_date(range.1, temporal))
    else {
        return Some(Outcome::Error("Invalid work hours range".into()));
    };
    Some(hours_result(start, end, temporal))
}

fn date_range(line: &str, temporal: &TemporalContext) -> Option<Outcome> {
    let lower = line.to_lowercase();
    for suffix in [" in workdays", " in work days", " in business days", " in weekdays"] {
        if !lower.ends_with(suffix) {
            continue;
        }
        let body = trim(&line[..line.len() - suffix.len()]);
        let Some((start, end)) = split_range(body, " to ") else {
            return None;
        };
        return range_count(start, end, temporal);
    }
    for (prefix, separator) in [
        ("workdays from ", " to "),
        ("work days from ", " to "),
        ("business days from ", " to "),
        ("weekdays from ", " to "),
        ("workdays between ", " and "),
        ("work days between ", " and "),
        ("business days between ", " and "),
        ("weekdays between ", " and "),
    ] {
        if !lower.starts_with(prefix) {
            continue;
        }
        let body = &line[prefix.len()..];
        let Some((start, end)) = split_range(body, separator) else {
            return Some(Outcome::Error("Invalid workday range".into()));
        };
        return range_count(start, end, temporal);
    }
    None
}

fn range_count(start_text: &str, end_text: &str, temporal: &TemporalContext) -> Option<Outcome> {
    let (start, _) = parse_date(start_text, temporal)?;
    let (end, _) = parse_date(end_text, temporal)?;
    let country = resolved_country(temporal);
    let catalog = HolidayCatalog::shared();
    match workdays_between(start, end, country.as_deref(), catalog) {
        Ok(days) => Some(Outcome::Result(Answer::Number {
            value: days as f64,
            unit: Some("workdays".into()),
            kind: NumericKind::Plain,
            fraction: None,
        })),
        Err(error) => Some(Outcome::Error(error.to_string())),
    }
}

fn generic_weeks(line: &str) -> Option<Outcome> {
    let lower = line.to_lowercase();
    for prefix in ["workdays in ", "work days in ", "business days in ", "weekdays in "] {
        if !lower.starts_with(prefix) {
            continue;
        }
        let body = trim(&line[prefix.len()..]);
        let Some((seconds, _)) = parse_chain(body) else {
            return Some(Outcome::Error("Invalid workday range".into()));
        };
        let weeks = seconds / 604_800.0;
        if !weeks.is_finite() || weeks < 0.0 {
            return Some(Outcome::Error("Invalid workday range".into()));
        }
        return Some(Outcome::Result(Answer::Number {
            value: weeks * WORKDAYS_PER_WEEK,
            unit: Some("workdays".into()),
            kind: NumericKind::Plain,
            fraction: None,
        }));
    }
    None
}

/// `<number> <alias>`; returns the numeric value and the NORMALIZED alias.
pub fn parse_count_maybe(text: &str) -> Option<(f64, &'static str)> {
    let trimmed = trim(text).to_lowercase();
    for alias in COUNT_ALIASES {
        if !trimmed.ends_with(alias) {
            continue;
        }
        let number_text = trim(&trimmed[..trimmed.len() - alias.len()]);
        if let Some(value) = number_text.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0) {
            return Some((value, alias));
        }
    }
    for alias in WEEK_ALIASES {
        let suffix = format!(" {alias}");
        if !trimmed.ends_with(&suffix) {
            continue;
        }
        let number_text = trim(&trimmed[..trimmed.len() - suffix.len()]);
        if let Some(value) = number_text.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0) {
            return Some((value, alias));
        }
    }
    None
}
