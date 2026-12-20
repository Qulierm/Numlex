//! Timestamp / ISO date-time lane.

use crate::answer::Answer;
use crate::dates;
use crate::temporal::clock::parse_clock;
use crate::temporal::context::{seconds_from_utc, swift_int, utc_from_seconds, Zone};
use crate::temporal::TemporalContext;
use crate::text::trim;
use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};

const MILLISECOND_THRESHOLD: f64 = 1e12;
const MAX_EPOCH: f64 = 8.64e15;

#[derive(Debug, Clone, Copy)]
pub struct ISOParsed {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub has_seconds: bool,
    pub offset_seconds: Option<i32>,
    pub epoch: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct EnglishDate {
    pub year: i64,
    pub month: i64,
    pub day: i64,
}

#[derive(Debug, Clone, Copy)]
pub struct ClockParts {
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub has_seconds: bool,
}

pub fn try_line(line: &str, temporal: &TemporalContext, format: &crate::region::NumberFormat) -> Option<Answer> {
    let trimmed = trim(line);
    if trimmed.is_empty() || trimmed.chars().count() > 160 {
        return None;
    }
    let lower = trimmed.to_lowercase();
    if lower == "current timestamp" || lower == "current unix timestamp" {
        return Some(Answer::Timestamp { seconds: temporal.now_seconds() });
    }
    for suffix in [" as iso8601", " as iso 8601", " as iso", " as timestamp"] {
        if !lower.ends_with(suffix) {
            continue;
        }
        let body = trim(&trimmed[..trimmed.len() - suffix.len()]);
        if body.is_empty() {
            return None;
        }
        return Some(match bridge(body, suffix != " as timestamp", temporal) {
            Ok(answer) => answer,
            Err(message) => Answer::error(message),
        });
    }
    if let Some(left) = right_side(trimmed, "date") {
        if let Some(seconds) = epoch_seconds(&ungrouped_epoch(left, format)) {
            return Some(match epoch_date(seconds, temporal) {
                Ok(answer) => answer,
                Err(message) => Answer::error(message),
            });
        }
        if let Some(iso) = parse_iso(left, temporal) {
            return Some(make_date_time(iso, false, temporal));
        }
        if let Some((date, clock)) = parse_english_date_time(left, temporal) {
            return Some(local_date_time(date, clock, temporal, false));
        }
        if let Some(date) = parse_english_date(left, temporal) {
            return Some(local_date_time(
                date,
                ClockParts { hour: 0, minute: 0, second: 0, has_seconds: false },
                temporal,
                false,
            ));
        }
        return None;
    }
    if let Some(left) = right_side(trimmed, "timestamp") {
        if let Some(iso) = parse_iso(left, temporal) {
            return Some(Answer::Timestamp { seconds: iso.epoch });
        }
        if let Some(seconds) = english_epoch_raw(left, temporal) {
            return Some(Answer::Timestamp { seconds });
        }
        if let Some(date) = parse_english_date(left, temporal) {
            if let Some(seconds) = local_noon_epoch(date, temporal) {
                return Some(Answer::Timestamp { seconds });
            }
        }
        return None;
    }
    None
}

fn bridge(body: &str, wants_iso: bool, temporal: &TemporalContext) -> Result<Answer, &'static str> {
    if let Some(iso) = parse_iso(body, temporal) {
        if wants_iso {
            return Ok(make_date_time(iso, true, temporal));
        }
        return Ok(Answer::Timestamp { seconds: iso.epoch });
    }
    if let Some((date, clock)) = parse_english_date_time(body, temporal) {
        if wants_iso {
            return Ok(local_date_time(date, clock, temporal, true));
        }
        if let Some(seconds) = english_epoch(date, clock, temporal) {
            return Ok(Answer::Timestamp { seconds });
        }
        return Err("Invalid date-time");
    }
    if let Some(date) = parse_english_date(body, temporal) {
        let midnight = ClockParts { hour: 0, minute: 0, second: 0, has_seconds: false };
        if wants_iso {
            return Ok(local_date_time(date, midnight, temporal, true));
        }
        if let Some(seconds) = local_noon_epoch(date, temporal) {
            return Ok(Answer::Timestamp { seconds });
        }
        return Err("Invalid date-time");
    }
    Err("Invalid date-time")
}

/// The editor groups the integer part while it is being typed, so the
/// epoch literal may arrive as `1,700,000,000`.
pub fn ungrouped_epoch(raw: &str, format: &crate::region::NumberFormat) -> String {
    let text = trim(raw);
    let mut candidates: Vec<char> = Vec::new();
    if format.legacy {
        candidates.push(',');
    } else {
        candidates.push(format.grouping_separator);
        candidates.extend(format.input_grouping.iter().copied());
    }
    for separator in candidates {
        if separator == '\0' || !text.contains(separator) {
            continue;
        }
        let negative = text.starts_with('-') || text.starts_with('+');
        let body = if negative { &text[1..] } else { text };
        let groups: Vec<&str> = body.split(separator).collect();
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if groups.len() < 2
            || !digits(groups[0])
            || groups[0].chars().count() > 3
            || !groups[1..].iter().all(|g| digits(g) && g.chars().count() == 3)
        {
            continue;
        }
        let sign = if negative { &text[..1] } else { "" };
        return format!("{sign}{}", groups.concat());
    }
    raw.to_owned()
}

/// `<number>` (seconds) or `>= 1e12` (milliseconds → /1000).
pub fn epoch_seconds(raw: &str) -> Option<f64> {
    let text = trim(raw);
    if text.is_empty() {
        return None;
    }
    let bytes = text.as_bytes();
    let mut i = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let int_start = i;
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    let had_int = i > int_start;
    if bytes.get(i) == Some(&b'.') {
        i += 1;
        let frac_start = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if !had_int && i == frac_start {
            return None;
        }
    } else if !had_int {
        return None;
    }
    if i != bytes.len() {
        return None;
    }
    let value: f64 = text.parse().ok().filter(|v: &f64| v.is_finite())?;
    let seconds = if value.abs() >= MILLISECOND_THRESHOLD { value / 1000.0 } else { value };
    (seconds.is_finite() && seconds.abs() <= MAX_EPOCH).then_some(seconds)
}

fn epoch_date(seconds: f64, temporal: &TemporalContext) -> Result<Answer, &'static str> {
    if !seconds.is_finite() || seconds.abs() > MAX_EPOCH {
        return Err("Invalid timestamp");
    }
    date_time_for_epoch(seconds, temporal.time_zone, temporal)
}

pub fn date_time_for_epoch(seconds: f64, zone: Zone, _temporal: &TemporalContext) -> Result<Answer, &'static str> {
    let Some(utc) = utc_from_seconds(seconds) else {
        return Err("Invalid timestamp");
    };
    let local = zone.local_datetime(utc);
    let fraction = seconds - seconds.trunc();
    let has_seconds = local.second() != 0 || fraction.abs() > 1e-9;
    Ok(Answer::DateTime {
        year: i64::from(local.year()),
        month: i64::from(local.month()),
        day: i64::from(local.day()),
        hour: i64::from(local.hour()),
        minute: i64::from(local.minute()),
        second: i64::from(local.second()),
        has_seconds,
        utc_offset_seconds: zone.offset_seconds(utc),
        iso: false,
    })
}

fn days_in_month(year: i64, month: i64) -> i64 {
    dates::days_in_month(year, month)
}

/// Strict ISO-8601 against the injected context.
pub fn parse_iso(raw: &str, temporal: &TemporalContext) -> Option<ISOParsed> {
    let text = trim(raw);
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    let digits = |i: &mut usize, n: usize| -> Option<i64> {
        let mut value = 0i64;
        for _ in 0..n {
            let c = *chars.get(*i)?;
            if !c.is_ascii_digit() {
                return None;
            }
            value = value * 10 + (c as u8 - b'0') as i64;
            *i += 1;
        }
        Some(value)
    };
    let take = |i: &mut usize, c: char| -> bool {
        if chars.get(*i) == Some(&c) {
            *i += 1;
            true
        } else {
            false
        }
    };
    let year = digits(&mut i, 4)?;
    if !take(&mut i, '-') {
        return None;
    }
    let month = digits(&mut i, 2)?;
    if !take(&mut i, '-') {
        return None;
    }
    let day = digits(&mut i, 2)?;
    let (mut hour, mut minute, mut second, mut has_seconds) = (0i64, 0i64, 0i64, false);
    let mut fraction = 0.0f64;
    if i < chars.len() {
        if !(take(&mut i, 'T') || take(&mut i, 't')) {
            return None;
        }
        let h = digits(&mut i, 2)?;
        if !take(&mut i, ':') {
            return None;
        }
        let m = digits(&mut i, 2)?;
        hour = h;
        minute = m;
        if take(&mut i, ':') {
            let s = digits(&mut i, 2)?;
            second = s;
            has_seconds = true;
        }
        if take(&mut i, '.') {
            let mut micro = String::new();
            while let Some(&c) = chars.get(i) {
                if c.is_ascii_digit() {
                    if micro.chars().count() < 9 {
                        micro.push(c);
                    }
                    i += 1;
                } else {
                    break;
                }
            }
            if micro.is_empty() {
                return None;
            }
            fraction = format!("0.{micro}").parse().unwrap_or(0.0);
        }
    }
    let mut offset: Option<i32> = None;
    if i < chars.len() {
        if take(&mut i, 'Z') || take(&mut i, 'z') {
            offset = Some(0);
        } else if matches!(chars.get(i), Some('+' | '-')) {
            let negative = chars.get(i) == Some(&'-');
            i += 1;
            let h = digits(&mut i, 2)?;
            let mut m = 0i64;
            if take(&mut i, ':') {
                m = digits(&mut i, 2)?;
            } else if chars.get(i).is_some_and(|c| c.is_ascii_digit()) {
                m = digits(&mut i, 2)?;
            }
            if h > 18 || m > 59 || h * 3600 + m * 60 > 18 * 3600 {
                return None;
            }
            offset = Some(((if negative { -1 } else { 1 }) * (h * 3600 + m * 60)) as i32);
        }
        if i != chars.len() {
            return None;
        }
    }
    if !(1..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=days_in_month(year, month)).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=59).contains(&second)
    {
        return None;
    }
    let naive = NaiveDate::from_ymd_opt(year as i32, month as u32, day as u32)?
        .and_hms_opt(hour as u32, minute as u32, second as u32)?;
    let instant = if let Some(offset) = offset {
        Zone::Fixed(offset).from_local(naive)?
    } else {
        let instant = temporal.time_zone.from_local(naive)?;
        let check = temporal.time_zone.local_datetime(instant);
        if i64::from(check.hour()) != hour || i64::from(check.minute()) != minute {
            return None;
        }
        instant
    };
    let epoch = seconds_from_utc(instant) + fraction;
    Some(ISOParsed {
        year,
        month,
        day,
        hour,
        minute,
        second,
        has_seconds,
        offset_seconds: offset,
        epoch,
    })
}

pub fn make_date_time(iso: ISOParsed, wants_iso: bool, temporal: &TemporalContext) -> Answer {
    let offset = if let Some(explicit) = iso.offset_seconds {
        explicit
    } else {
        utc_from_seconds(iso.epoch)
            .map(|utc| temporal.time_zone.offset_seconds(utc))
            .unwrap_or(0)
    };
    Answer::DateTime {
        year: iso.year,
        month: iso.month,
        day: iso.day,
        hour: iso.hour,
        minute: iso.minute,
        second: iso.second,
        has_seconds: iso.has_seconds,
        utc_offset_seconds: offset,
        iso: wants_iso,
    }
}

fn right_side<'a>(line: &'a str, keyword: &str) -> Option<&'a str> {
    let lower = line.to_lowercase();
    for separator in [" to ", " in "] {
        let suffix = format!("{separator}{keyword}");
        if !lower.ends_with(&suffix) {
            continue;
        }
        let cut = line.len().checked_sub(suffix.len())?;
        if !line.is_char_boundary(cut) {
            continue;
        }
        let left = trim(&line[..cut]);
        if !left.is_empty() {
            return Some(left);
        }
    }
    None
}

fn current_year(temporal: &TemporalContext) -> i64 {
    temporal.today_local().0
}

pub fn parse_english_date_time(
    raw: &str,
    temporal: &TemporalContext,
) -> Option<(EnglishDate, ClockParts)> {
    let tokens: Vec<&str> = raw.split([' ', '\t']).filter(|t| !t.is_empty()).collect();
    let mut consumed = 0;
    let date = parse_english_date_tokens(&tokens, &mut consumed, current_year(temporal))?;
    if consumed >= tokens.len() {
        return None;
    }
    let clock_text = tokens[consumed..].join(" ");
    let clock = parse_clock(&clock_text)?;
    Some((
        date,
        ClockParts {
            hour: clock.hour,
            minute: clock.minute,
            second: clock.second,
            has_seconds: clock.has_seconds,
        },
    ))
}

pub fn parse_english_date(raw: &str, temporal: &TemporalContext) -> Option<EnglishDate> {
    let tokens: Vec<&str> = raw.split([' ', '\t']).filter(|t| !t.is_empty()).collect();
    let mut consumed = 0;
    let date = parse_english_date_tokens(&tokens, &mut consumed, current_year(temporal))?;
    (consumed == tokens.len()).then_some(date)
}

fn clean(token: &str) -> &str {
    token.strip_suffix(',').unwrap_or(token)
}

fn parse_english_date_tokens(
    tokens: &[&str],
    consumed: &mut usize,
    current_year: i64,
) -> Option<EnglishDate> {
    if tokens.is_empty() {
        return None;
    }
    let first = clean(tokens[0]);
    if let Some(month) = dates::month_named(&first.to_lowercase()) {
        if tokens.len() < 2 {
            return None;
        }
        let day = swift_int(clean(tokens[1]))?;
        let mut year = current_year;
        *consumed = 2;
        if tokens.len() > 2 {
            if let Some(y) = swift_int(clean(tokens[2])) {
                if clean(tokens[2]).chars().count() == 4 {
                    year = y;
                    *consumed = 3;
                }
            }
        }
        return Some(EnglishDate { year, month, day });
    }
    let day = swift_int(first)?;
    if tokens.len() < 2 {
        return None;
    }
    let month = dates::month_named(&clean(tokens[1]).to_lowercase())?;
    let mut year = current_year;
    *consumed = 2;
    if tokens.len() > 2 {
        if let Some(y) = swift_int(clean(tokens[2])) {
            if clean(tokens[2]).chars().count() == 4 {
                year = y;
                *consumed = 3;
            }
        }
    }
    Some(EnglishDate { year, month, day })
}

fn valid_date(date: EnglishDate) -> bool {
    (1..=9999).contains(&date.year)
        && (1..=12).contains(&date.month)
        && (1..=days_in_month(date.year, date.month)).contains(&date.day)
}

fn english_epoch_raw(raw: &str, temporal: &TemporalContext) -> Option<f64> {
    let (date, clock) = parse_english_date_time(raw, temporal)?;
    english_epoch(date, clock, temporal)
}

fn local_naive(date: EnglishDate, hour: u32, minute: u32, second: u32) -> Option<NaiveDateTime> {
    NaiveDate::from_ymd_opt(date.year as i32, date.month as u32, date.day as u32)?
        .and_hms_opt(hour, minute, second)
}

pub fn english_epoch(date: EnglishDate, clock: ClockParts, temporal: &TemporalContext) -> Option<f64> {
    if !valid_date(date)
        || !(0..=23).contains(&clock.hour)
        || !(0..=59).contains(&clock.minute)
        || !(0..=59).contains(&clock.second)
    {
        return None;
    }
    let naive = local_naive(date, clock.hour as u32, clock.minute as u32, clock.second as u32)?;
    let instant = temporal.time_zone.from_local(naive)?;
    let check = temporal.time_zone.local_datetime(instant);
    if i64::from(check.hour()) != clock.hour || i64::from(check.minute()) != clock.minute {
        return None;
    }
    Some(seconds_from_utc(instant))
}

pub fn local_date_time(
    date: EnglishDate,
    clock: ClockParts,
    temporal: &TemporalContext,
    iso: bool,
) -> Answer {
    let offset = if let Some(epoch) = english_epoch(date, clock, temporal) {
        utc_from_seconds(epoch)
            .map(|utc| temporal.time_zone.offset_seconds(utc))
            .unwrap_or_else(|| temporal.time_zone.offset_seconds(temporal.now))
    } else {
        temporal.time_zone.offset_seconds(temporal.now)
    };
    Answer::DateTime {
        year: date.year,
        month: date.month,
        day: date.day,
        hour: clock.hour,
        minute: clock.minute,
        second: clock.second,
        has_seconds: clock.has_seconds,
        utc_offset_seconds: offset,
        iso,
    }
}

pub fn local_noon_epoch(date: EnglishDate, temporal: &TemporalContext) -> Option<f64> {
    if !valid_date(date) {
        return None;
    }
    let naive = local_naive(date, 12, 0, 0)?;
    let instant = temporal.time_zone.from_local(naive)?;
    Some(seconds_from_utc(instant))
}
