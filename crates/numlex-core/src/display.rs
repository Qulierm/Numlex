//! Answers as text: what a row shows and what a copy puts on the clipboard.

use crate::answer::Answer;
use crate::currency;
use crate::dates;
use crate::format;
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
    Some(match answer {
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
        Answer::Error(_) => return None,
    })
}

/// The sum of all plain results, for the bar under the answers. Rows that are
/// totals themselves do not count twice.
pub fn sum(lines: &[SheetLine]) -> Option<f64> {
    let amounts = lines.iter().filter(|line| !line.is_total).filter_map(|line| match &line.result {
        LineResult::Answer(Answer::Number { kind: NumericKind::TimecodeSeconds, .. }) => None,
        LineResult::Answer(
            Answer::Number { value, .. } | Answer::Variable { value, .. } | Answer::Money { value, .. },
        ) => value.is_finite().then_some(*value),
        LineResult::Answer(Answer::Integer { value, .. } | Answer::IntegerVariable { value, .. }) => {
            Some(*value as f64)
        }
        _ => None,
    });
    amounts.fold(None, |sum, amount| Some(sum.unwrap_or(0.0) + amount)).filter(|sum| sum.is_finite())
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
    if format.legacy {
        return currency::format_money(value, code);
    }
    if !value.is_finite() {
        return format::display_value(value, 2, &NumberFormat::legacy());
    }
    let upper = code.to_ascii_uppercase();
    let sign = if value < 0.0 { "-" } else { "" };
    let magnitude = value.abs();
    let body = if magnitude >= format::SCIENTIFIC_THRESHOLD {
        let raw = format::scientific(magnitude);
        match raw.split_once('e') {
            Some((mantissa, exponent)) if format.decimal_separator != '.' => format!(
                "{}e{exponent}",
                mantissa.replace('.', &format.decimal_separator.to_string())
            ),
            _ => raw,
        }
    } else {
        let digits = if currency::minor_digits(&upper) == 0 {
            0
        } else {
            2
        };
        let rounded = format::round_half_even(magnitude, digits);
        let (integer, fraction) = rounded.split_once('.').unwrap_or((&rounded, ""));
        let integer = if format.display_grouping {
            format::group(integer, format.grouping_separator)
        } else {
            integer.to_owned()
        };
        if digits > 0 {
            format!("{integer}{}{fraction}", format.decimal_separator)
        } else {
            integer
        }
    };
    match currency::symbol(&upper) {
        Some(symbol) => format!("{sign}{symbol}{body}"),
        None => format!("{sign}{body} {upper}"),
    }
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
            let shown = format::display_value(value, dp, &plain_format);
            match unit {
                Some(unit) => format!("{shown} {unit}"),
                None => shown,
            }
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
