//! Currency symbols and codes: finding them on a line, formatting amounts.

use crate::format::{display_value, group, round_half_even, scientific, SCIENTIFIC_THRESHOLD};
use crate::rates::Rates;
use crate::region::NumberFormat;
use crate::units::{resolve_expression, UnitKind, CURRENCY_CODES};
use std::ops::Range;
use std::sync::LazyLock;

/// One symbol per currency, used both ways. `¥` is the yen; the yuan needs
/// `CN¥`.
#[rustfmt::skip]
pub const MARKERS: &[(&str, &str)] = &[
    ("NZ$", "NZD"), ("CA$", "CAD"), ("HK$", "HKD"), ("MX$", "MXN"), ("NT$", "TWD"),
    ("A$", "AUD"), ("S$", "SGD"), ("R$", "BRL"), ("CN¥", "CNY"),
    ("Rp", "IDR"), ("RM", "MYR"), ("zł", "PLN"), ("Kč", "CZK"),
    ("$", "USD"), ("€", "EUR"), ("£", "GBP"), ("¥", "JPY"), ("₽", "RUB"),
    ("₩", "KRW"), ("₹", "INR"), ("₺", "TRY"), ("₴", "UAH"), ("₫", "VND"),
    ("₱", "PHP"), ("฿", "THB"), ("₪", "ILS"), ("₦", "NGN"), ("₾", "GEL"),
    ("₸", "KZT"), ("₮", "MNT"), ("₯", "LAK"), ("៛", "KHR"), ("₡", "CRC"),
    ("₲", "PYG"), ("₵", "GHS"),
];

/// Longest first, so `CA$` wins over `$`.
static LONGEST_FIRST: LazyLock<Vec<&str>> = LazyLock::new(|| {
    let mut markers: Vec<&str> = MARKERS.iter().map(|(marker, _)| *marker).collect();
    markers.sort_by_key(|m| (std::cmp::Reverse(m.chars().count()), *m));
    markers
});

pub fn code_for_marker(marker: &str) -> Option<&'static str> {
    MARKERS.iter().find(|(m, _)| *m == marker).map(|(_, code)| *code)
}

pub fn symbol(code: &str) -> Option<&'static str> {
    MARKERS.iter().find(|(_, c)| c.eq_ignore_ascii_case(code)).map(|(marker, _)| *marker)
}

/// The symbol that starts at byte `at`.
pub fn marker_at(line: &str, at: usize) -> Option<&'static str> {
    let rest = line.get(at..)?;
    LONGEST_FIRST.iter().find(|m| rest.starts_with(**m)).copied()
}

/// The upper-case code for `usd` in any case.
pub fn canonical_code(text: &str) -> Option<&'static str> {
    CURRENCY_CODES.iter().find(|code| code.eq_ignore_ascii_case(text)).copied()
}

/// Decimals of the currency by ISO 4217.
pub fn minor_digits(code: &str) -> usize {
    match code.to_ascii_uppercase().as_str() {
        "BIF" | "CLP" | "DJF" | "GNF" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF" | "UGX"
        | "VND" | "VUV" | "XAF" | "XOF" | "XPF" => 0,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        "CLF" => 4,
        _ => 2,
    }
}

/// `$1,234.50`, `-₽500.00`, `12.00 CHF` in the notation of old sheets.
pub fn format_money(value: f64, code: &str) -> String {
    if !value.is_finite() {
        return display_value(value, 2, &NumberFormat::legacy());
    }
    let magnitude = value.abs();
    let body = if magnitude >= SCIENTIFIC_THRESHOLD {
        scientific(magnitude)
    } else {
        let text = round_half_even(magnitude, minor_digits(code));
        match text.split_once('.') {
            Some((int, frac)) => format!("{}.{frac}", group(int, ',')),
            None => group(&text, ','),
        }
    };
    with_symbol(value < 0.0, &body, code)
}

pub fn with_symbol(negative: bool, body: &str, code: &str) -> String {
    let sign = if negative { "-" } else { "" };
    match symbol(code) {
        Some(symbol) => format!("{sign}{symbol}{body}"),
        None => format!("{sign}{body} {}", code.to_uppercase()),
    }
}

/// A currency written next to an amount. Ranges are bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    pub code: &'static str,
    pub range: Range<usize>,
    /// `$` rather than `usd`.
    pub is_symbol: bool,
    pub before_amount: bool,
    pub amount_end: usize,
}

/// Every currency on the line, in order.
pub fn mentions(line: &str) -> Vec<Mention> {
    let mut found = symbols(line);
    found.extend(codes(line));
    found.sort_by_key(|m| m.range.start);
    found
}

pub fn symbols(line: &str) -> Vec<Mention> {
    let mut found = Vec::new();
    for range in marker_ranges(line) {
        let Some(code) = code_for_marker(&line[range.clone()]) else { continue };
        let before_amount = line[range.end..].starts_with(|c: char| c.is_ascii_digit() || c == '.');
        let amount_end = if before_amount { amount_end(line, range.end) } else { range.start };
        found.push(Mention { code, range, is_symbol: true, before_amount, amount_end });
    }
    found
}

/// Symbols glued to an amount on either side. A letter marker must not run
/// into a word: `5RM` is money, `5RMS` is not.
pub fn marker_ranges(line: &str) -> Vec<Range<usize>> {
    let bytes = line.as_bytes();
    let byte = |i: usize| bytes.get(i).copied().unwrap_or(0);
    let mut found = Vec::new();
    for marker in LONGEST_FIRST.iter() {
        let mut start = 0;
        while let Some(offset) = line[start..].find(marker) {
            let at = start + offset;
            let end = at + marker.len();
            let before = at.checked_sub(1).map_or(0, byte);
            let after = byte(end);
            let compact = at >= 2
                && matches!(before, b'k' | b'm' | b'K' | b'M')
                && (byte(at - 2).is_ascii_digit() || byte(at - 2) == b'.');
            let into_word = marker.starts_with(char::is_alphabetic) && after.is_ascii_alphabetic();
            let suffix = !after.is_ascii_digit() && !into_word && (before.is_ascii_digit() || compact);
            let prefix = (after.is_ascii_digit() || after == b'.')
                && !before.is_ascii_alphanumeric()
                && before != b'$';
            start = if suffix || prefix {
                found.push(at..end);
                end
            } else {
                at + line[at..].chars().next().map_or(1, char::len_utf8)
            };
        }
    }
    found.sort_by_key(|r| r.start);
    found
}

/// Codes after an amount: `500 usd`. A lower-case word that is a unit stays
/// one: `250 cup` is a volume, not Cuban pesos.
pub fn codes(line: &str) -> Vec<Mention> {
    let mut found = Vec::new();
    for (i, c) in line.char_indices() {
        if !c.is_ascii_digit() && c != '.' {
            continue;
        }
        let rest = &line[i + 1..];
        let word = rest.trim_start();
        let start = line.len() - word.len();
        let length = word.bytes().take_while(|b| b.is_ascii_alphabetic()).count();
        let next = word.as_bytes().get(3).copied().unwrap_or(0);
        if word.len() == rest.len() || length != 3 || next.is_ascii_digit() || next == b'_' {
            continue;
        }
        let word = &word[..3];
        let Some(code) = canonical_code(word) else { continue };
        if word != code && is_other_unit(word) {
            continue;
        }
        let amount_end = line[..start].trim_end_matches([' ', '\t']).len();
        let range = start..start + 3;
        found.push(Mention { code, range, is_symbol: false, before_amount: false, amount_end });
    }
    found
}

fn is_other_unit(word: &str) -> bool {
    resolve_expression(&word.to_lowercase())
        .is_some_and(|unit| !matches!(unit.kind, UnitKind::Currency(_)))
}

fn is_digit_separator(c: char) -> bool {
    matches!(c, ',' | '.' | '\'' | '\u{a0}' | '\u{202f}')
}

/// The end of an amount that starts right after its symbol: `$1,200.50k`.
fn amount_end(line: &str, start: usize) -> usize {
    let rest = &line[start..];
    let mut length = 0;
    let mut chars = rest.chars().peekable();
    while let Some(c) = chars.next() {
        let separator = length > 0
            && (is_digit_separator(c) || c == ' ')
            && chars.peek().is_some_and(char::is_ascii_digit);
        if !c.is_ascii_digit() && !separator {
            break;
        }
        length += c.len_utf8();
    }
    if length == 0 {
        return start;
    }
    for suffix in [&['k', 'K', 'm', 'M'][..], &['%'][..]] {
        length += usize::from(rest[length..].starts_with(suffix));
    }
    start + length
}

/// The start of the amount that ends at `end`: a number or a bracketed
/// expression.
pub fn amount_start(line: &str, end: usize) -> usize {
    let head = &line[..end];
    if head.ends_with(')') {
        let mut depth = 0;
        for (i, b) in head.bytes().enumerate().rev() {
            match b {
                b')' => depth += 1,
                b'(' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return i;
            }
        }
        return end;
    }
    let mut start = end;
    for (i, c) in head.char_indices().rev() {
        let suffix = matches!(c, 'k' | 'K' | 'm' | 'M')
            && head[..i].ends_with(|c: char| c.is_ascii_digit() || c == '.');
        if !c.is_ascii_digit() && !is_digit_separator(c) && !suffix {
            break;
        }
        start = i;
    }
    start
}

/// Units of `anchor` per one `code`.
pub fn factor(code: &str, anchor: &str, rates: &Rates) -> Option<f64> {
    rates.rate(&code.to_uppercase(), &anchor.to_uppercase()).filter(|r| r.is_finite())
}
