//! Answers as text: what a row shows and what a copy puts on the clipboard.

use crate::answer::Answer;
use crate::currency;
use crate::dates;
use crate::format;
use crate::geo::{DMSTools, GeoPresentation};
use crate::integer;
use crate::number::{NumericKind, Rational};
use crate::region::NumberFormat;
use crate::sheet::{LineResult, SheetLine};
use crate::units::CURRENCY_CODES;

/// What the answer column shows. `None` leaves the row empty, as for an error.
pub fn row(result: &LineResult, decimal_places: usize, format: &NumberFormat) -> Option<String> {
    let LineResult::Answer(Answer::Number { value, unit, kind: NumericKind::Plain, .. }) = result
    else {
        return full(result, decimal_places, format);
    };
    // Only plain rows may be compact: `100k` still copies as `100,000`.
    Some(quantity(*value, unit.as_deref(), decimal_places, format))
}

/// The same answer in full, for the clipboard.
pub fn full(result: &LineResult, decimal_places: usize, format: &NumberFormat) -> Option<String> {
    let LineResult::Answer(answer) = result else { return None };
    let text = match answer {
        Answer::Number { value, unit, kind, fraction } => match unit.as_deref() {
            Some(code) if is_currency_code(code) => money(*value, code, format),
            unit => kinded(*value, unit, *kind, *fraction, decimal_places, format),
        },
        Answer::Variable { value, kind, fraction, .. } => {
            kinded(*value, None, *kind, *fraction, decimal_places, format)
        }
        Answer::Integer { value, radix } => integer(*value, *radix, format),
        Answer::IntegerVariable { value, radix, .. } => {
            integer(*value, if *value < 0 { 10 } else { *radix }, format)
        }
        Answer::Money { value, code } => money(*value, code, format),
        Answer::Date { date, show_year } => dates::display(*date, *show_year),
        Answer::Boolean(value) => value.to_string(),
        Answer::Clock { hour, minute, second, has_seconds, day_offset } => {
            crate::temporal::display::clock_text(
                format.clock_style(),
                *hour,
                *minute,
                *second,
                *has_seconds,
                *day_offset,
            )
        }
        Answer::Laptime { seconds } => crate::temporal::display::laptime_text(*seconds),
        Answer::DateTime {
            year,
            month,
            day,
            hour,
            minute,
            second,
            has_seconds,
            utc_offset_seconds,
            iso,
        } => crate::temporal::display::date_time_text(
            *year,
            *month,
            *day,
            *hour,
            *minute,
            *second,
            *has_seconds,
            *utc_offset_seconds,
            *iso,
            format.clock_style(),
        ),
        Answer::Timestamp { seconds } => {
            crate::temporal::display::timestamp_text(*seconds, decimal_places, format)?
        }
        Answer::Timecode { frames, fps } => crate::temporal::display::timecode_text(*frames, *fps),
        Answer::FrameCount { frames } => {
            crate::temporal::display::frames_text(*frames, format)
        }

        Answer::Location { coordinate, .. } => GeoPresentation::coordinate_text(*coordinate, format),
        Answer::Dms(parts) => DMSTools::display(*parts, format),

        Answer::Error(_) => return None,
    };
    Some(text)
}

/// What a line adds to the total of its sheet. Rows that are totals
/// themselves do not count twice.
pub fn amount(line: &SheetLine) -> Option<f64> {
    if line.is_total {
        return None;
    }
    match &line.result {
        LineResult::Answer(Answer::Number { kind: NumericKind::TimecodeSeconds, .. }) => None,
        LineResult::Answer(
            Answer::Number { value, .. } | Answer::Variable { value, .. } | Answer::Money { value, .. },
        ) => value.is_finite().then_some(*value),
        LineResult::Answer(Answer::Integer { value, .. } | Answer::IntegerVariable { value, .. }) => {
            Some(*value as f64)
        }
        _ => None,
    }
}

/// The sum of all plain results, for the bar under the answers.
pub fn sum(amounts: &[f64]) -> Option<f64> {
    // `sum()` starts at -0.
    (!amounts.is_empty()).then(|| amounts.iter().fold(0.0, |a, b| a + b)).filter(|sum: &f64| sum.is_finite())
}

pub(crate) fn is_currency_code(label: &str) -> bool {
    label.len() == 3 && CURRENCY_CODES.iter().any(|c| c.eq_ignore_ascii_case(label))
}

pub(crate) fn unit_text(unit: &str, value: f64) -> String {
    if unit == "workdays" && (value - 1.0).abs() < 1e-9 {
        "workday".to_owned()
    } else {
        unit.to_owned()
    }
}

/// Regional money presentation; legacy keeps the fixed en_US form.
pub(crate) fn money(value: f64, code: &str, format: &NumberFormat) -> String {
    currency::with_symbol(value < 0.0, &money_body(value.abs(), code, format), code)
}

/// The amount alone, with as many decimals as the currency has.
pub(crate) fn money_body(magnitude: f64, code: &str, format: &NumberFormat) -> String {
    if !magnitude.is_finite() {
        return format::display_value(magnitude, 2, format);
    }
    if magnitude >= format::SCIENTIFIC_THRESHOLD {
        let text = format::scientific(magnitude);
        return text.replace('.', &format.decimal_separator.to_string());
    }
    let rounded = format::round_half_even(magnitude, currency::minor_digits(&code.to_ascii_uppercase()));
    let (integer, fraction) = rounded.split_once('.').unwrap_or((&rounded, ""));
    let integer = if format.display_grouping || format.legacy {
        format::group(integer, format.grouping_separator)
    } else {
        integer.to_owned()
    };
    let point = if fraction.is_empty() { String::new() } else { format.decimal_separator.to_string() };
    format!("{integer}{point}{fraction}")
}

pub(crate) fn integer(value: i64, radix: u32, format: &NumberFormat) -> String {
    if radix != 10 {
        return integer::format_integer(value, radix);
    }
    let sign = if value < 0 { "-" } else { "" };
    let magnitude = value.unsigned_abs().to_string();
    let separator = if format.decimal_comma() {
        format.grouping_separator
    } else {
        ','
    };
    format!("{sign}{}", format::group(&magnitude, separator))
}

pub(crate) fn kinded(
    value: f64,
    unit: Option<&str>,
    kind: NumericKind,
    fraction: Option<Rational>,
    dp: usize,
    format: &NumberFormat,
) -> String {
    let plain_format = format.without_compact_notation();
    match kind {
        NumericKind::Plain | NumericKind::TimecodeSeconds => {
            let shown = format::display_value(value, dp, &plain_format);
            match unit {
                Some(unit) => format!("{shown} {}", unit_text(unit, value)),
                None => shown,
            }
        }
        NumericKind::Percent => format!(
            "{}%",
            format::display_value(value * 100.0, dp, &plain_format)
        ),
        NumericKind::Fraction => match fraction {
            Some(f) => format!("{}/{}", f.numerator, f.denominator),
            None => format::display_value(value, dp, &plain_format),
        },
        NumericKind::Multiplier => format!("{}x", format::display_value(value, dp, &plain_format)),
        NumericKind::Duration => match unit {
            Some(unit) => crate::duration_display::text(value, unit, dp, format),
            None => format::display_value(value, dp, &plain_format),
        },
        NumericKind::Timespan => {
            if let Some(unit) = unit {
                if let Some(span) = crate::temporal::display::timespan_text_for_quantity(
                    value, unit, dp, format,
                ) {
                    return span;
                }
                let shown = format::display_value(value, dp, &plain_format);
                return format!("{shown} {unit}");
            }
            format::display_value(value, dp, &plain_format)
        }
    }
}

pub(crate) fn quantity(value: f64, unit: Option<&str>, dp: usize, format: &NumberFormat) -> String {
    if let Some(unit) = unit.filter(|u| is_currency_code(u)) {
        return money(value, unit, format);
    }
    let shown = format::display_value(value, dp, format);
    match unit {
        Some(unit) => format!("{shown} {}", unit_text(unit, value)),
        None => shown,
    }
}
