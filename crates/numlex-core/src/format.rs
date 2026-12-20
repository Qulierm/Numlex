//! Display formatting. Stored values are never rounded here.

use crate::region::NumberFormat;

/// From here on values are shown in scientific notation.
pub const SCIENTIFIC_THRESHOLD: f64 = 1e16;

pub fn display_value(value: f64, decimal_places: usize, format: &NumberFormat) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "+∞" } else { "-∞" }.into();
    }
    if value.abs() >= SCIENTIFIC_THRESHOLD {
        return localize(&scientific(value), format);
    }
    if format.compact_notation && value.abs() >= 1000.0 {
        return compact(value, decimal_places, format);
    }
    if value.fract() == 0.0 {
        let digits = (value as i64).to_string();
        return if format.display_grouping || format.legacy {
            group(&digits, format.grouping_separator)
        } else {
            digits
        };
    }
    let text = trim_zeros(&fixed(value, decimal_places)).to_owned();
    match text.split_once('.') {
        Some((int, frac)) if !format.legacy && format.display_grouping => {
            format!("{}{}{frac}", group(int, format.grouping_separator), format.decimal_separator)
        }
        _ => localize(&text, format),
    }
}

/// `%.Nf` that stops where the shortest text of the value stops, so binary
/// noise past the 16th digit never shows.
pub fn fixed(value: f64, places: usize) -> String {
    let text = shortest(value);
    let places = match text.split_once('.') {
        Some((_, frac)) if !text.contains('e') => places.min(frac.len()),
        _ => places,
    };
    format!("{value:.places$}")
}

/// The shortest text that reads back as the same value, in Swift's spelling:
/// `14.0`, `1e+16`, `1e-05`. Past 2^53 not every integer exists, so Swift
/// switches to the exponent there.
pub fn shortest(value: f64) -> String {
    let magnitude = value.abs();
    if magnitude != 0.0 && !(1e-4..=9_007_199_254_740_992.0).contains(&magnitude) {
        let text = format!("{value:e}");
        let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        let sign = if exponent.starts_with('-') { '-' } else { '+' };
        return format!("{mantissa}e{sign}{:0>2}", exponent.trim_start_matches('-'));
    }
    format!("{value:?}")
}

/// Trailing zeros of the fraction only: `10` keeps its zero.
fn trim_zeros(s: &str) -> &str {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { s }
}

/// Groups the digits of an integer text, keeping its sign in front.
pub fn group(integer: &str, separator: char) -> String {
    let (sign, digits) = match integer.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", integer),
    };
    let mut out = String::from(sign);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(separator);
        }
        out.push(c);
    }
    out
}

fn localize(text: &str, format: &NumberFormat) -> String {
    if format.legacy {
        return text.to_owned();
    }
    text.replace('.', &format.decimal_separator.to_string())
}

/// `100k`, `2.5B`. Past a thousand trillions the suffix stays `T`.
fn compact(value: f64, decimal_places: usize, format: &NumberFormat) -> String {
    let magnitude = value.abs();
    let (suffix, factor) = [("T", 1e12), ("B", 1e9), ("M", 1e6)]
        .into_iter()
        .find(|(_, factor)| magnitude / factor >= 1.0)
        .unwrap_or(("k", 1e3));
    let sign = if value < 0.0 { "-" } else { "" };
    let text = fixed(magnitude / factor, decimal_places);
    format!("{sign}{}{suffix}", localize(trim_zeros(&text), format))
}

/// `5e+22`, `-2.5e-200`.
pub fn scientific(value: f64) -> String {
    let magnitude = value.abs();
    let mut exponent = magnitude.log10().floor() as i32;
    let mut mantissa = magnitude / 10f64.powf(f64::from(exponent));
    // log10 is not exact at powers of ten.
    if mantissa >= 10.0 {
        exponent += 1;
        mantissa /= 10.0;
    }
    if mantissa < 1.0 {
        exponent -= 1;
        mantissa *= 10.0;
    }
    let sign = if value < 0.0 { "-" } else { "" };
    let text = format!("{mantissa:.6}");
    format!("{sign}{}e{exponent:+}", trim_zeros(&text))
}

/// Removes binary noise by keeping 15 significant digits. The number of
/// decimals the user wants to see plays no part: a value rounded for display
/// would feed the next line (`10/3` shown as 3.33, times 3 = 9.99).
pub fn round_result(value: f64) -> f64 {
    if !value.is_finite() || value.fract() == 0.0 {
        return value;
    }
    format!("{value:.14e}").parse().unwrap_or(value)
}
