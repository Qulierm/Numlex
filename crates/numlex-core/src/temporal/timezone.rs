//! Timezone lane: `time in Tokyo`, `Moscow time`, `3pm London in Tokyo`,
//! `difference between London and Tokyo`.

use crate::answer::Answer;
use crate::number::NumericKind;
use crate::temporal::clock::parse_clock_operand;
use crate::temporal::context::{swift_int, TemporalContext, Zone};
use crate::temporal::timezone_catalog::{normalized_name, CityLookup, TimezoneCatalog};
use crate::temporal::TemporalPreferences;
use crate::text::trim;
use chrono::{Datelike, NaiveDate, Timelike};

pub enum Outcome {
    Result(Answer),
    Error(&'static str),
    NotMine,
}

/// Resolves a place phrase to an IANA/fixed zone id.
pub fn resolve_zone(
    raw: &str,
    catalog: &TimezoneCatalog,
    preferences: &TemporalPreferences,
) -> Option<String> {
    let text = trim(raw);
    if text.is_empty() {
        return None;
    }
    let key = normalized_name(text);
    if built_in_zone(text, catalog).is_none() {
        for custom in &preferences.custom_time_zones {
            if custom.is_valid() && normalized_name(&custom.name) == key {
                return catalog
                    .canonical_zone(&custom.identifier)
                    .or_else(|| Some(custom.identifier.clone()));
            }
        }
    }
    built_in_zone(text, catalog)
}

/// The bundled resolution sources only (no custom aliases).
pub fn built_in_zone(raw: &str, catalog: &TimezoneCatalog) -> Option<String> {
    let text = trim(raw);
    if text.is_empty() {
        return None;
    }
    if let Some(fixed) = fixed_offset_zone(text) {
        return Some(fixed);
    }
    if let Some(iana) = catalog.canonical_zone(text) {
        return Some(iana);
    }
    match catalog.zone_for_city(text) {
        CityLookup::Zone(zone) => return Some(zone),
        CityLookup::Ambiguous(_) => return None,
        CityLookup::Unknown => {}
    }
    if let CityLookup::Zone(zone) = catalog.zone_for_city(&format!("{text} City")) {
        return Some(zone);
    }
    if let Some(country) = catalog.zone_for_country_name(text) {
        return Some(country);
    }
    if text.chars().count() == 2 {
        if let Some(country) = catalog.zone_for_country(text) {
            return Some(country);
        }
    }
    catalog.zone_for_airport_code(text)
}

/// Fixed abbreviations and `GMT±H[:MM]` offsets.
pub fn fixed_offset_zone(raw: &str) -> Option<String> {
    let upper = raw.to_uppercase().replace(' ', "");
    let fixed = match upper.as_str() {
        "GMT" | "UTC" | "Z" => Some("UTC"),
        "EST" => Some("Etc/GMT+5"),
        "EDT" => Some("Etc/GMT+4"),
        "CST" => Some("Etc/GMT+6"),
        "CDT" => Some("Etc/GMT+5"),
        "MST" => Some("Etc/GMT+7"),
        "MDT" => Some("Etc/GMT+6"),
        "PST" => Some("Etc/GMT+8"),
        "PDT" => Some("Etc/GMT+7"),
        "AKST" => Some("Etc/GMT+9"),
        "AKDT" => Some("Etc/GMT+8"),
        "HST" => Some("Etc/GMT+10"),
        "AEST" => Some("UTC+10"),
        "AEDT" => Some("UTC+11"),
        "ACST" => Some("UTC+9:30"),
        "ACDT" => Some("UTC+10:30"),
        "AWST" => Some("UTC+8"),
        "NZST" => Some("UTC+12"),
        "NZDT" => Some("UTC+13"),
        "BST" => Some("UTC+1"),
        "CET" => Some("UTC+1"),
        "CEST" => Some("UTC+2"),
        "EET" => Some("UTC+2"),
        "EEST" => Some("UTC+3"),
        "MSK" => Some("UTC+3"),
        "JST" => Some("UTC+9"),
        "KST" => Some("UTC+9"),
        "HKT" => Some("UTC+8"),
        "SGT" => Some("UTC+8"),
        _ => None,
    };
    if let Some(zone) = fixed {
        return Some(zone.to_owned());
    }
    let rest = upper.strip_prefix("GMT").or_else(|| upper.strip_prefix("UTC"))?;
    let sign = if rest.starts_with('-') {
        -1
    } else if rest.starts_with('+') {
        1
    } else {
        return None;
    };
    let body = &rest[1..];
    let parts: Vec<&str> = body.split(':').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() || parts.len() > 2 {
        return None;
    }
    let hours = swift_int(parts[0])?;
    if !(0..=14).contains(&hours) {
        return None;
    }
    let mut minutes = 0i64;
    if parts.len() == 2 {
        let m = swift_int(parts[1])?;
        if !(0..=59).contains(&m) {
            return None;
        }
        minutes = m;
    }
    if minutes == 0 && hours != 0 {
        let inverted = -sign * hours;
        return Some(format!(
            "Etc/GMT{}{}",
            if inverted > 0 { "+" } else { "-" },
            inverted.abs()
        ));
    }
    let seconds = sign * (hours * 3600 + minutes * 60);
    if seconds == 0 {
        Some("UTC".into())
    } else {
        Some(format!(
            "UTC{}{}:{minutes:02}",
            if sign > 0 { "+" } else { "-" },
            hours
        ))
    }
}

pub fn try_line(line: &str, temporal: &TemporalContext) -> Outcome {
    let trimmed = trim(line);
    if trimmed.is_empty() || trimmed.chars().count() > 120 {
        return Outcome::NotMine;
    }
    let Some(catalog) = TimezoneCatalog::shared() else {
        return Outcome::NotMine;
    };
    if let Some(outcome) = difference_shape(trimmed, catalog, temporal) {
        return outcome;
    }
    if let Some(outcome) = query_shape(trimmed, catalog, temporal) {
        return outcome;
    }
    if let Some(outcome) = conversion_shape(trimmed, catalog, temporal) {
        return outcome;
    }
    Outcome::NotMine
}

fn difference_shape(
    line: &str,
    catalog: &TimezoneCatalog,
    temporal: &TemporalContext,
) -> Option<Outcome> {
    let lower = line.to_lowercase();
    let mut body: Option<&str> = None;
    for prefix in ["time difference between ", "difference between ", "time difference from "] {
        if lower.starts_with(prefix) {
            body = Some(&line[prefix.len()..]);
            break;
        }
    }
    let body = body?;
    for separator in [" and ", " & ", " vs "] {
        let Some(range) = body.find(separator) else { continue };
        let left = &body[..range];
        let right = &body[range + separator.len()..];
        let (Some(a), Some(b)) = (
            resolve_zone(left, catalog, &temporal.preferences),
            resolve_zone(right, catalog, &temporal.preferences),
        ) else {
            return Some(Outcome::Error("Unknown timezone"));
        };
        let (Some(za), Some(zb)) = (Zone::from_identifier(&a), Zone::from_identifier(&b)) else {
            return Some(Outcome::Error("Unknown timezone"));
        };
        let offset_a = za.offset_seconds(temporal.now);
        let offset_b = zb.offset_seconds(temporal.now);
        return Some(Outcome::Result(Answer::Number {
            value: f64::from(offset_b - offset_a),
            unit: Some("s".into()),
            kind: NumericKind::Duration,
            fraction: None,
        }));
    }
    None
}

fn query_shape(
    line: &str,
    catalog: &TimezoneCatalog,
    temporal: &TemporalContext,
) -> Option<Outcome> {
    let lower = line.to_lowercase();
    let mut place: Option<&str> = None;
    let mut wants_date = false;
    if lower.starts_with("time in ") {
        place = Some(&line["time in ".len()..]);
    } else if lower.starts_with("date in ") {
        place = Some(&line["date in ".len()..]);
        wants_date = true;
    } else if lower.ends_with(" time") {
        place = Some(&line[..line.len() - " time".len()]);
    } else if matches!(lower.as_str(), "date" | "today" | "time" | "now") {
        return None;
    }
    let phrase = trim(place?);
    if phrase.is_empty() {
        return None;
    }
    let Some(zone_id) = resolve_zone(phrase, catalog, &temporal.preferences) else {
        return Some(Outcome::Error("Unknown timezone"));
    };
    let Some(zone) = Zone::from_identifier(&zone_id) else {
        return Some(Outcome::Error("Unknown timezone"));
    };
    Some(Outcome::Result(render(temporal.now, zone, wants_date, temporal)))
}

fn conversion_shape(
    line: &str,
    catalog: &TimezoneCatalog,
    temporal: &TemporalContext,
) -> Option<Outcome> {
    let mut separator_range: Option<(usize, usize)> = None;
    for separator in [" in ", " to "] {
        if let Some(range) = line.rfind(separator) {
            if separator_range.is_none() || range > separator_range.unwrap().0 {
                separator_range = Some((range, separator.len()));
            }
        }
    }
    let (start, sep_len) = separator_range?;
    let left = &line[..start];
    let target = trim(&line[start + sep_len..]);
    if crate::units::resolve_expression(target).is_some() {
        return None;
    }
    let Some(zone_b_id) = resolve_zone(target, catalog, &temporal.preferences) else {
        return None;
    };
    let words: Vec<&str> = left.split(' ').filter(|w| !w.is_empty()).collect();
    if words.len() < 2 {
        return None;
    }
    let mut clock_text: Option<String> = None;
    let mut source_words: Vec<&str> = Vec::new();
    let max = (words.len() - 1).min(2);
    for count in (1..=max).rev() {
        let candidate = words[..count].join(" ");
        if parse_clock_operand(&candidate).is_some() {
            clock_text = Some(candidate);
            source_words = words[count..].to_vec();
            break;
        }
    }
    let clock = parse_clock_operand(&clock_text?)?;
    if source_words.is_empty() {
        return None;
    }
    let source_phrase = source_words.join(" ");
    let Some(zone_a_id) = resolve_zone(&source_phrase, catalog, &temporal.preferences) else {
        return Some(Outcome::Error("Unknown timezone"));
    };
    let (Some(zone_a), Some(zone_b)) = (
        Zone::from_identifier(&zone_a_id),
        Zone::from_identifier(&zone_b_id),
    ) else {
        return Some(Outcome::Error("Unknown timezone"));
    };
    let (year, month, day) = temporal.today_local();
    let Some(naive) = NaiveDate::from_ymd_opt(year as i32, month as u32, day as u32)
        .and_then(|d| d.and_hms_opt(clock.hour as u32, clock.minute as u32, clock.second as u32))
    else {
        return Some(Outcome::Error("Invalid timezone conversion"));
    };
    let Some(instant) = zone_a.from_local(naive) else {
        return Some(Outcome::Error("Invalid timezone conversion"));
    };
    let verify = zone_a.local_datetime(instant);
    if i64::from(verify.hour()) != clock.hour || i64::from(verify.minute()) != clock.minute {
        return Some(Outcome::Error("Invalid timezone conversion"));
    }
    Some(Outcome::Result(render(instant, zone_b, false, temporal)))
}

fn render(instant: chrono::DateTime<chrono::Utc>, zone: Zone, wants_date: bool, temporal: &TemporalContext) -> Answer {
    let parts = zone.local_datetime(instant);
    if wants_date {
        return Answer::Date {
            date: crate::dates::Date::new(
                i64::from(parts.year()),
                i64::from(parts.month()),
                i64::from(parts.day()),
            ),
            show_year: false,
        };
    }
    // Swift's `Calendar.ordinality(of: .day, in: .era, for:)` resolves
    // era day numbers on UTC days even when the calendar carries another
    // timeZone; the qualification therefore compares UTC calendar dates.
    let day_offset = (instant.date_naive() - temporal.now.date_naive()).num_days() as i32;
    Answer::Clock {
        hour: i64::from(parts.hour()),
        minute: i64::from(parts.minute()),
        second: i64::from(parts.second()),
        has_seconds: false,
        day_offset,
    }
}
