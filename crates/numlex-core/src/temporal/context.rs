//! The immutable temporal context and its persisted preferences.

use chrono::{DateTime, Duration, NaiveDateTime, Offset as _, TimeZone as _, Utc};
use chrono_tz::Tz;

use crate::dates::Date;
use crate::region::NumberFormat;

/// The clock presentation style: 12-hour with am/pm, or 24-hour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClockStyle {
    #[default]
    TwelveHour,
    TwentyFourHour,
}

impl ClockStyle {
    pub fn is_twelve(self) -> bool {
        matches!(self, ClockStyle::TwelveHour)
    }
}

/// The six app languages. Temporal output currently keeps deterministic
/// English day words, matching Swift's localization table fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppLanguage {
    #[default]
    En,
    Ru,
    De,
    Fr,
    It,
    Zh,
}

impl AppLanguage {
    pub fn code(self) -> &'static str {
        match self {
            AppLanguage::En => "en",
            AppLanguage::Ru => "ru",
            AppLanguage::De => "de",
            AppLanguage::Fr => "fr",
            AppLanguage::It => "it",
            AppLanguage::Zh => "zh",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Some(match code.to_ascii_lowercase().as_str() {
            "en" => AppLanguage::En,
            "ru" => AppLanguage::Ru,
            "de" => AppLanguage::De,
            "fr" => AppLanguage::Fr,
            "it" => AppLanguage::It,
            "zh" => AppLanguage::Zh,
            _ => return None,
        })
    }
}

/// One user-defined timezone alias: a name and a validated IANA id.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomTimeZone {
    pub id: String,
    pub name: String,
    pub identifier: String,
}

impl CustomTimeZone {
    pub fn new(name: impl Into<String>, identifier: impl Into<String>) -> Self {
        CustomTimeZone {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.into(),
            identifier: identifier.into(),
        }
    }

    pub fn with_id(id: impl Into<String>, name: impl Into<String>, identifier: impl Into<String>) -> Self {
        CustomTimeZone { id: id.into(), name: name.into(), identifier: identifier.into() }
    }

    /// Usable only with a non-empty name and an identifier the zone
    /// database actually knows (the Swift `TimeZone(identifier:)` check).
    pub fn is_valid(&self) -> bool {
        !self.name.trim_matches(|c: char| c.is_whitespace()).is_empty()
            && Zone::from_identifier(&self.identifier).is_some()
    }
}

impl<'de> serde::Deserialize<'de> for CustomTimeZone {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let text = |key: &str| {
            value.get(key).and_then(|v| v.as_str()).unwrap_or("").to_owned()
        };
        Ok(CustomTimeZone { id: text("id"), name: text("name"), identifier: text("identifier") })
    }
}

/// The temporal preferences: the only persisted temporal state.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemporalPreferences {
    /// Working hours in one workday (1...24, default 8).
    pub hours_per_workday: f64,
    /// `automatic` (derive from the regional locale) or an explicit code.
    pub holiday_region: String,
    /// User-defined timezone aliases (max 100).
    pub custom_time_zones: Vec<CustomTimeZone>,
}

impl Default for TemporalPreferences {
    fn default() -> Self {
        Self::defaults()
    }
}

/// Tolerant per-key decode: a missing key, a malformed value or a wrong
/// JSON type falls back to the default instead of failing the whole
/// store, matching the Swift `TemporalPreferences` decoder.
impl<'de> serde::Deserialize<'de> for TemporalPreferences {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let hours = value
            .get("hoursPerWorkday")
            .and_then(|v| v.as_f64())
            .map(TemporalPreferences::clamped_hours)
            .unwrap_or(8.0);
        let region = value
            .get("holidayRegion")
            .and_then(|v| v.as_str())
            .filter(|r| !r.is_empty())
            .unwrap_or(TemporalPreferences::AUTOMATIC_HOLIDAY_REGION)
            .to_owned();
        let zones = value
            .get("customTimeZones")
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        serde_json::from_value::<CustomTimeZone>(item.clone()).ok()
                    })
                    .take(TemporalPreferences::MAX_CUSTOM_TIME_ZONES)
                    .collect()
            })
            .unwrap_or_default();
        Ok(TemporalPreferences { hours_per_workday: hours, holiday_region: region, custom_time_zones: zones })
    }
}

impl TemporalPreferences {
    pub const MAX_CUSTOM_TIME_ZONES: usize = 100;
    pub const AUTOMATIC_HOLIDAY_REGION: &'static str = "automatic";

    pub fn defaults() -> Self {
        TemporalPreferences {
            hours_per_workday: 8.0,
            holiday_region: Self::AUTOMATIC_HOLIDAY_REGION.to_owned(),
            custom_time_zones: Vec::new(),
        }
    }

    pub fn new(
        hours_per_workday: f64,
        holiday_region: impl Into<String>,
        custom_time_zones: Vec<CustomTimeZone>,
    ) -> Self {
        let region = holiday_region.into();
        TemporalPreferences {
            hours_per_workday: Self::clamped_hours(hours_per_workday),
            holiday_region: if region.is_empty() {
                Self::AUTOMATIC_HOLIDAY_REGION.to_owned()
            } else {
                region
            },
            custom_time_zones: custom_time_zones
                .into_iter()
                .take(Self::MAX_CUSTOM_TIME_ZONES)
                .collect(),
        }
    }

    /// Finite clamp to 1...24; anything non-finite falls back to 8.
    pub fn clamped_hours(value: f64) -> f64 {
        if !value.is_finite() {
            return 8.0;
        }
        value.clamp(1.0, 24.0)
    }
}

/// A resolved timezone: an IANA zone with its rules or a fixed offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Iana(Tz),
    /// Seconds east of UTC.
    Fixed(i32),
}

impl Zone {
    /// The real timezone for a resolved identifier (an IANA id/alias or
    /// the fixed `GMT`/`UTC` forms). Mirrors Swift `TimezoneLane.timeZone`.
    pub fn from_identifier(identifier: &str) -> Option<Zone> {
        if let Ok(zone) = identifier.parse::<Tz>() {
            return Some(Zone::Iana(zone));
        }
        let rest = identifier.strip_prefix("GMT").or_else(|| identifier.strip_prefix("UTC"))?;
        if rest.is_empty() {
            return Some(Zone::Fixed(0));
        }
        let sign = if rest.starts_with('-') {
            -1
        } else if rest.starts_with('+') {
            1
        } else {
            return None;
        };
        let parts: Vec<&str> = rest[1..].split(':').filter(|p| !p.is_empty()).collect();
        let hours: i64 = match parts.first() {
            Some(text) => swift_int(text)?,
            None => 0,
        };
        let minutes: i64 = if parts.len() > 1 {
            swift_int(parts[1]).unwrap_or(0)
        } else {
            0
        };
        if !(0..=18).contains(&hours) || !(0..=59).contains(&minutes) {
            return None;
        }
        Some(Zone::Fixed((sign * (hours * 3600 + minutes * 60)) as i32))
    }

    /// Seconds east of UTC at one instant.
    pub fn offset_seconds(&self, utc: DateTime<Utc>) -> i32 {
        match self {
            Zone::Iana(zone) => utc.with_timezone(zone).offset().fix().local_minus_utc(),
            Zone::Fixed(seconds) => *seconds,
        }
    }

    /// Wall components at one instant.
    pub fn local_datetime(&self, utc: DateTime<Utc>) -> NaiveDateTime {
        match self {
            Zone::Iana(zone) => utc.with_timezone(zone).naive_local(),
            Zone::Fixed(seconds) => (utc + Duration::seconds(i64::from(*seconds))).naive_utc(),
        }
    }

    /// The UTC instant of a local wall time, or None in a DST gap.
    /// Ambiguous fall-back times take the earlier occurrence, matching
    /// Foundation's calendar resolution.
    pub fn from_local(&self, local: NaiveDateTime) -> Option<DateTime<Utc>> {
        match self {
            Zone::Iana(zone) => match zone.from_local_datetime(&local) {
                chrono::LocalResult::Single(value) => Some(value.with_timezone(&Utc)),
                chrono::LocalResult::Ambiguous(earliest, _) => Some(earliest.with_timezone(&Utc)),
                chrono::LocalResult::None => None,
            },
            Zone::Fixed(seconds) => Some(
                (local - Duration::seconds(i64::from(*seconds))).and_utc(),
            ),
        }
    }
}

pub fn swift_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse::<i64>().ok()
}

pub fn swift_uint(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse::<u64>().ok()
}

/// The UTC DateTime for an epoch-seconds value (floor to whole seconds).
pub fn utc_from_seconds(seconds: f64) -> Option<DateTime<Utc>> {
    if !seconds.is_finite() {
        return None;
    }
    let whole = seconds.floor();
    if !(i64::MIN as f64..=i64::MAX as f64).contains(&whole) {
        return None;
    }
    DateTime::from_timestamp(whole as i64, 0)
}

pub fn seconds_from_utc(utc: DateTime<Utc>) -> f64 {
    utc.timestamp() as f64 + f64::from(utc.timestamp_subsec_nanos()) / 1e9
}

/// ONE immutable temporal context captured per sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct TemporalContext {
    pub now: DateTime<Utc>,
    pub time_zone: Zone,
    pub clock_style: ClockStyle,
    pub language: AppLanguage,
    pub preferences: TemporalPreferences,
    /// The active number context's ISO region code (`US`, `DE`, ...).
    pub locale_region: Option<String>,
}

impl TemporalContext {
    pub const MAX_YEAR_SPAN: i64 = 5000;

    pub fn new(
        now: DateTime<Utc>,
        time_zone: Zone,
        clock_style: ClockStyle,
        language: AppLanguage,
        preferences: TemporalPreferences,
        locale_region: Option<String>,
    ) -> Self {
        TemporalContext { now, time_zone, clock_style, language, preferences, locale_region }
    }

    /// The deterministic default used when a line context carries none:
    /// `today` at 12:00 UTC, UTC zone, preferences defaults, and the
    /// clock style/region implied by the number format.
    pub fn default_from(today: Date, format: &NumberFormat) -> Self {
        let now = chrono::NaiveDate::from_ymd_opt(today.year as i32, today.month as u32, today.day as u32)
            .and_then(|date| date.and_hms_opt(12, 0, 0))
            .map(|naive| naive.and_utc())
            .unwrap_or_else(|| DateTime::from_timestamp(0, 0).expect("epoch"));
        TemporalContext {
            now,
            time_zone: Zone::Iana(chrono_tz::Tz::UTC),
            clock_style: format.clock_style(),
            language: AppLanguage::En,
            preferences: TemporalPreferences::defaults(),
            locale_region: format.locale_region().map(str::to_owned),
        }
    }

    pub fn now_seconds(&self) -> f64 {
        seconds_from_utc(self.now)
    }

    pub fn today_local(&self) -> (i64, i64, i64) {
        let local = self.time_zone.local_datetime(self.now);
        let (year, month, day) = (
            i64::from(local.date().year()),
            i64::from(local.date().month() as u32),
            i64::from(local.date().day()),
        );
        (year, month, day)
    }

    pub fn today_date(&self) -> Date {
        let (year, month, day) = self.today_local();
        Date::new(year, month, day)
    }

    /// The clock text for a wall time, with the day qualification.
    pub fn clock_text(&self, hour: i64, minute: i64, second: i64, has_seconds: bool, day_offset: i32) -> String {
        crate::temporal::display::clock_text(
            self.clock_style,
            hour,
            minute,
            second,
            has_seconds,
            day_offset,
        )
    }

    pub fn laptime_text(seconds: f64) -> String {
        crate::temporal::display::laptime_text(seconds)
    }
}

// Needed for today_local's date methods.
use chrono::Datelike;
