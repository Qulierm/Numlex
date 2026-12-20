//! Temporal text: clocks, lap times, date-times, timecodes and timespans.

use crate::dates;
use crate::format::display_value;
use crate::region::NumberFormat;
use crate::temporal::ClockStyle;
use crate::units::{dims, resolve_expression};

const TIME: crate::units::Dims = dims(0, 0, 1, 0, 0);

fn wall_clock(style: ClockStyle, hour: i64, minute: i64, second: i64, has_seconds: bool) -> String {
    match style {
        ClockStyle::TwelveHour => {
            let display_hour = if hour.rem_euclid(12) == 0 { 12 } else { hour.rem_euclid(12) };
            let suffix = if hour < 12 { "am" } else { "pm" };
            let mut text = format!("{display_hour}:{minute:02}");
            if has_seconds {
                text.push_str(&format!(":{second:02}"));
            }
            format!("{text} {suffix}")
        }
        ClockStyle::TwentyFourHour => {
            let mut text = format!("{hour:02}:{minute:02}");
            if has_seconds {
                text.push_str(&format!(":{second:02}"));
            }
            text
        }
    }
}

/// The clock text for a wall time: 12-hour (`5:45 pm`) or 24-hour
/// (`17:45`), with the seconds field only when the value carries one,
/// and a day qualification when the day differs.
pub fn clock_text(
    style: ClockStyle,
    hour: i64,
    minute: i64,
    second: i64,
    has_seconds: bool,
    day_offset: i32,
) -> String {
    let time = wall_clock(style, hour, minute, second, has_seconds);
    match day_offset {
        1 => format!("Tomorrow {time}"),
        -1 => format!("Yesterday {time}"),
        0 => time,
        other => {
            let sign = if other > 0 { "+" } else { "" };
            format!("{sign}{other} Days {time}")
        }
    }
}

/// The elapsed/laptime text: always `HH:MM:SS` with at least two digits
/// per field, fractional seconds when present.
pub fn laptime_text(seconds: f64) -> String {
    if !seconds.is_finite() {
        return "—".into();
    }
    let negative = seconds < 0.0;
    let raw = seconds.abs();
    let total = if raw < 1e13 { (raw * 100.0).round() / 100.0 } else { raw };
    let hours = format!("{:02.0}", (total / 3600.0).floor());
    let minutes = (total % 3600.0 / 60.0) as i64;
    let secs = total % 60.0;
    let secs_text = if (secs - secs.round()).abs() < 1e-6 {
        format!("{:02}", secs.round() as i64)
    } else {
        format!("{secs:05.2}")
    };
    format!("{}{}:{:02}:{}", if negative { "-" } else { "" }, hours, minutes, secs_text)
}

/// The ONE date-time rendering: canonical ISO 8601 or the regional
/// 12/24-hour clock style with the deterministic English date.
pub fn date_time_text(
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    has_seconds: bool,
    utc_offset_seconds: i32,
    iso: bool,
    style: ClockStyle,
) -> String {
    if iso {
        let offset = if utc_offset_seconds == 0 {
            "Z".to_owned()
        } else {
            let sign = if utc_offset_seconds < 0 { "-" } else { "+" };
            let a = i64::from(utc_offset_seconds).abs();
            format!("{sign}{:02}:{:02}", a / 3600, (a % 3600) / 60)
        };
        return format!(
            "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}{offset}"
        );
    }
    let clock = wall_clock(style, hour, minute, second, has_seconds);
    format!(
        "{} {clock}",
        dates::display(dates::Date::new(year, month, day), true)
    )
}

pub fn timestamp_text(seconds: f64, decimal_places: usize, format: &NumberFormat) -> Option<String> {
    seconds.is_finite().then(|| {
        display_value(seconds, decimal_places, &format.without_compact_notation())
    })
}

/// The shared `HH:MM:SS:FF` timecode text with zero-padded fields; the
/// frame field is at least two digits wide.
pub fn timecode_text(frames: i64, fps: i32) -> String {
    if fps < 1 {
        return "00:00:00:00".into();
    }
    let total = frames.max(0);
    let fps64 = i64::from(fps);
    let ff = total % fps64;
    let total_seconds = total / fps64;
    let ss = total_seconds % 60;
    let mm = (total_seconds / 60) % 60;
    let hh = total_seconds / 3600;
    let frame_width = (fps - 1).to_string().len().max(2);
    format!("{hh:02}:{mm:02}:{ss:02}:{ff:0frame_width$}")
}

/// The grouped frame-count text (`43,440 frames`).
pub fn frames_text(frames: i64, format: &NumberFormat) -> String {
    let sign = if frames < 0 { "-" } else { "" };
    let magnitude = frames.unsigned_abs().to_string();
    let separator = if format.decimal_separator == ',' { format.grouping_separator } else { ',' };
    format!("{sign}{} frames", crate::format::group(&magnitude, separator))
}

struct Piece {
    seconds: f64,
    full_singular: &'static str,
    full_plural: &'static str,
    short: &'static str,
}

const PIECES: [Piece; 7] = [
    Piece { seconds: 31_556_952.0, full_singular: "yr", full_plural: "yr", short: "yr" },
    Piece { seconds: 2_629_746.0, full_singular: "mo", full_plural: "mo", short: "mo" },
    Piece { seconds: 604_800.0, full_singular: "week", full_plural: "weeks", short: "wk" },
    Piece { seconds: 86_400.0, full_singular: "day", full_plural: "days", short: "d" },
    Piece { seconds: 3_600.0, full_singular: "hour", full_plural: "hours", short: "h" },
    Piece { seconds: 60.0, full_singular: "minute", full_plural: "minutes", short: "min" },
    Piece { seconds: 1.0, full_singular: "second", full_plural: "seconds", short: "s" },
];

fn round_to_places(value: f64, places: usize) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let scale = 10f64.powi(places.min(12) as i32);
    let rounded = (value * scale).round() / scale;
    if rounded.is_finite() { rounded } else { value }
}

fn number_text(value: f64, places: usize, format: &NumberFormat) -> String {
    display_value(value, places.min(10), &format.without_compact_notation())
}

fn is_time_unit(unit_label: &str) -> Option<f64> {
    let unit = resolve_expression(unit_label)?;
    if unit.is_linear() && unit.dims() == TIME {
        Some(unit.to_base())
    } else {
        None
    }
}

/// The timespan text for a quantity in a T^1 unit, or None when the unit
/// is not a time unit or the value is non-finite.
pub fn timespan_text_for_quantity(
    value: f64,
    unit_label: &str,
    decimal_places: usize,
    format: &NumberFormat,
) -> Option<String> {
    if !value.is_finite() {
        return None;
    }
    let base = is_time_unit(unit_label)?;
    let seconds = value * base;
    if !seconds.is_finite() {
        return None;
    }
    timespan_text_seconds(seconds, decimal_places, format)
}

/// The timespan text for an exact number of seconds.
pub fn timespan_text_seconds(
    seconds: f64,
    decimal_places: usize,
    format: &NumberFormat,
) -> Option<String> {
    if !seconds.is_finite() || seconds.abs() > 8.64e15 {
        return None;
    }
    let style_full = seconds.abs() >= 3_600.0;
    let places = decimal_places.min(10);
    let negative = seconds < 0.0;
    let mut total = seconds.abs();
    let rounded_total = round_to_places(total, places);
    let rounded_integer = rounded_total.round();
    if (rounded_total - rounded_integer).abs() <= 1e-9 {
        total = rounded_integer;
    } else {
        total = rounded_total;
    }
    let mut parts: Vec<String> = Vec::new();
    if total > 0.0 && total < 1.0 {
        let ms = round_to_places(total * 1000.0, 3 + places);
        if ms >= 1000.0 {
            total = 1.0;
        } else if ms > 0.0 {
            parts.push(format!("{} ms", number_text(ms, places, format)));
        }
    }
    if total >= 1.0 {
        let mut rest = total;
        let use_months = total >= PIECES[0].seconds;
        for piece in &PIECES {
            if !use_months && piece.full_singular == "mo" {
                continue;
            }
            let count = (rest / piece.seconds).floor();
            if count > 0.0 {
                rest -= count * piece.seconds;
                let text = number_text(count, places, format);
                let label = if style_full {
                    if (count - 1.0).abs() < 1e-9 { piece.full_singular } else { piece.full_plural }
                } else {
                    piece.short
                };
                parts.push(format!("{text} {label}"));
            }
        }
        if rest > 0.0 {
            if rest < 1.0 {
                let ms = round_to_places(rest * 1000.0, 3 + places);
                if ms > 0.0 && ms < 1000.0 {
                    parts.push(format!("{} ms", number_text(ms, places, format)));
                }
            } else {
                let piece = &PIECES[PIECES.len() - 1];
                let text = number_text(rest, places, format);
                let label = if style_full {
                    if (rest - 1.0).abs() < 1e-9 { piece.full_singular } else { piece.full_plural }
                } else {
                    piece.short
                };
                parts.push(format!("{text} {label}"));
            }
        }
    }
    if parts.is_empty() {
        return Some("0 s".into());
    }
    Some(format!("{}{}", if negative { "-" } else { "" }, parts.join(" ")))
}
