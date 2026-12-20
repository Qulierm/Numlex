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

/// Exactly `digits` decimals, with halves of the decimal text rounded to the
/// even digit: 0.125 is 0.12 and 2.675 is 2.68.
pub fn round_half_even(value: f64, digits: usize) -> String {
    let text = shortest_decimal(value.abs());
    let (int, frac) = text.split_once('.').unwrap_or((&text, ""));
    let mut kept: Vec<u8> = int.bytes().chain(frac.bytes().take(digits)).collect();
    kept.resize(int.len() + digits, b'0');
    let rest = frac.get(digits..).unwrap_or("");
    let odd = kept.last().is_some_and(|d| d % 2 == 1);
    let half = rest.strip_prefix('5').map(|tail| odd || tail.bytes().any(|d| d != b'0'));
    if half.unwrap_or(rest.as_bytes().first() > Some(&b'5')) {
        let nines = kept.iter().rev().take_while(|d| **d == b'9').count();
        let keep = kept.len() - nines;
        kept[keep..].fill(b'0');
        match keep.checked_sub(1) {
            Some(i) => kept[i] += 1,
            None => kept.insert(0, b'1'),
        }
    }
    let sign = if value < 0.0 { "-" } else { "" };
    let (int, frac) = kept.split_at(kept.len() - digits);
    let text = |d: &[u8]| String::from_utf8_lossy(d).into_owned();
    let point = if digits > 0 { "." } else { "" };
    format!("{sign}{}{point}{}", text(int), text(frac))
}

/// The shortest text that reads back as the same value, in Swift's spelling:
/// `14.0`, `1e+16`, `1e-05`. Past 2^53 not every integer exists, so Swift
/// switches to the exponent there.
pub fn shortest(value: f64) -> String {
    let magnitude = value.abs();
    if magnitude != 0.0 && !(1e-4..=9_007_199_254_740_992.0).contains(&magnitude) {
        let text = shortest_digits(value);
        let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        let sign = if exponent.starts_with('-') { '-' } else { '+' };
        return format!("{mantissa}e{sign}{:0>2}", exponent.trim_start_matches('-'));
    }
    let plain = shortest_decimal(value);
    if plain.contains('.') || !value.is_finite() { plain } else { plain + ".0" }
}

/// `1.25e-7`. Of two shortest texts equally close to the value Rust takes the
/// larger, Swift the even one: 926420244419873.25 ends in .2, not .3.
fn shortest_digits(value: f64) -> String {
    let text = format!("{value:e}");
    let Some((mantissa, exponent)) = text.split_once('e') else { return text };
    let digits = mantissa.bytes().filter(u8::is_ascii_digit).count();
    if digits < 15 || mantissa.as_bytes()[mantissa.len() - 1] % 2 == 0 {
        return text;
    }
    // A tie is exactly one 5 past the last kept digit.
    let exact = format!("{value:.*e}", digits + 40);
    let (kept, rest) = exact.split_at(mantissa.len());
    let rest = rest.split('e').next().unwrap_or("");
    let tie = rest.strip_prefix('5').is_some_and(|zeros| zeros.bytes().all(|d| d == b'0'));
    if tie { format!("{kept}e{exponent}") } else { text }
}

/// The same digits without an exponent: `1234.5`, `0.00012`.
fn shortest_decimal(value: f64) -> String {
    let text = format!("{value}");
    let digits = text.bytes().filter(u8::is_ascii_digit).count();
    if digits < 15 || !text.contains('.') {
        return text;
    }
    let Some(last) = shortest_digits(value).split('e').next().and_then(|m| m.chars().last()) else {
        return text;
    };
    format!("{}{last}", &text[..text.len() - 1])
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

/// The digits in front of an exponent and the exponent. `whole` says how many
/// of them stand before the point.
pub(crate) fn mantissa(magnitude: f64, places: usize, whole: impl Fn(i32) -> usize) -> (String, i32) {
    let parse = |text: &str| text.split_once('e').map_or((String::new(), 0), |(digits, exponent)| {
        (digits.replace('.', ""), exponent.parse().unwrap_or(0))
    });
    let (_, exact) = parse(&format!("{magnitude:e}"));
    let (mut digits, exponent) = parse(&format!("{magnitude:.*e}", whole(exact) + places - 1));
    let whole = whole(exponent);
    if exponent != exact {
        // Rounded up to a power of ten, which can move the point.
        digits = format!("{:0<1$}", 1, whole + places);
    }
    if places > 0 {
        digits.insert(whole, '.');
    }
    let shift = if magnitude == 0.0 { 0 } else { exponent - (whole as i32 - 1) };
    (digits, shift)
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

#[cfg(test)]
mod tests {
    use super::round_half_even;

    #[test]
    fn rounds_halves_to_even() {
        for (value, digits, text) in
            [(0.125, 2, "0.12"), (0.375, 2, "0.38"), (2.675, 2, "2.68"), (9.995, 2, "10.00"), (0.5, 0, "0"), (99.6, 0, "100"), (-1.0, 3, "-1.000")]
        {
            assert_eq!(round_half_even(value, digits), text);
        }
    }

    #[test]
    #[allow(clippy::excessive_precision)] // The ties need every digit.
    fn ties_go_to_the_even_digit() {
        assert_eq!(super::shortest(926_420_244_419_873.25), "926420244419873.2");
        assert_eq!(super::shortest(926_420_244_419_873.75), "926420244419873.8");
    }
}
