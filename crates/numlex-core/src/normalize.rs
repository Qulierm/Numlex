//! Rewrites typed numbers into the one shape the tokenizer reads: a dot for
//! decimals, no grouping, `3k` and `2m` expanded.

use crate::text::is_number;
use crate::functions;
use crate::region::NumberFormat;

pub fn normalize(expr: &str, format: &NumberFormat) -> String {
    let separated = normalize_separators(expr, format);
    let thousands = expand_suffix(&separated, 'k', "1000");
    expand_suffix(&thousands, 'm', "1000000")
}

fn normalize_separators(expr: &str, format: &NumberFormat) -> String {
    let chars: Vec<char> = expr.chars().collect();
    let calls = functions::call_context(&chars);
    let is_digit = |i: usize| chars.get(i).is_some_and(|c| is_number(*c));
    let is_group = |c: char| {
        !format.legacy && (c == format.grouping_separator || format.input_grouping.contains(&c))
    };

    let mut out = String::with_capacity(expr.len());
    // `1, 5` reads as `1.5`: the space goes with the comma.
    let mut skip_space = false;
    for (i, &c) in chars.iter().enumerate() {
        if std::mem::take(&mut skip_space) && c == ' ' {
            continue;
        }
        if c == ',' && format.decimal_comma() {
            if i > 0 && is_digit(i - 1) && (is_digit(i + 1) || calls.depth[i] == 0) {
                out.push('.');
                skip_space = !is_digit(i + 1);
            } else {
                out.push(c);
            }
        } else if c == ',' {
            if calls.depth[i] > 0 && !functions::is_grouping_comma(&chars, i) {
                out.push(c);
            }
        } else if !(is_group(c) && is_well_formed_group(&chars, i)) {
            out.push(c);
        }
    }
    out
}

/// One to three digits before, exactly three after, and no identifier that
/// the digits would fuse into (`a 234`).
fn is_well_formed_group(chars: &[char], i: usize) -> bool {
    let before = chars[..i].iter().rev().take_while(|c| is_number(**c)).count();
    let after = chars[i + 1..].iter().take_while(|c| is_number(**c)).count();
    let in_word = (i - before)
        .checked_sub(1)
        .is_some_and(|k| chars[k].is_alphabetic() || chars[k] == '_');
    (1..=3).contains(&before) && after == 3 && !in_word
}

/// `3k` -> `(3*1000)`, `2.5 M` -> `(2.5*1000000)`, at a word boundary only.
fn expand_suffix(input: &str, suffix: char, factor: &str) -> String {
    // Case folding also maps the Kelvin sign to `k`.
    let is_suffix = |c: char| c.to_lowercase().eq([suffix]);
    if !input.contains(is_suffix) {
        return input.to_owned();
    }
    let chars: Vec<char> = input.chars().collect();
    let digits_from = |start: usize| {
        start + chars[start..].iter().take_while(|c| c.is_ascii_digit()).count()
    };
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < chars.len() {
        let integer_end = digits_from(i);
        if integer_end == i {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let mut end = integer_end;
        if chars.get(end) == Some(&'.') && digits_from(end + 1) > end + 1 {
            end = digits_from(end + 1);
        }
        let at = end + chars[end..].iter().take_while(|c| c.is_whitespace()).count();
        let matched = chars.get(at).is_some_and(|c| is_suffix(*c))
            && !chars.get(at + 1).is_some_and(|c| continues_word(*c));
        if matched {
            let number: String = chars[i..end].iter().collect();
            out.push_str(&format!("({number}*{factor})"));
            i = at + 1;
        } else {
            // The fraction may start a match of its own: `1.000.000 m`.
            out.extend(&chars[i..integer_end]);
            i = integer_end;
        }
    }
    out
}

/// `²` does not continue a word, so `3 m²` expands exactly as `3 m` does.
fn continues_word(c: char) -> bool {
    c.is_alphabetic() || c.is_ascii_digit() || c == '_' || ('\u{300}'..='\u{36f}').contains(&c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::{NumberRegion, RegionalPreferences};

    fn region(region: NumberRegion) -> NumberFormat {
        let prefs = RegionalPreferences { region, ..Default::default() };
        NumberFormat::resolve(Some(&prefs), (".", ","))
    }

    #[test]
    fn strips_grouping_and_expands_suffixes() {
        let n = |s| normalize(s, &NumberFormat::legacy());
        assert_eq!(n("1,234 + 1"), "1234 + 1");
        assert_eq!(n("sum(1, 234)"), "sum(1, 234)");
        assert_eq!(n("sum(1,234)"), "sum(1234)");
        assert_eq!(n("3k + 2.5 M"), "(3*1000) + (2.5*1000000)");
        assert_eq!(n("3km"), "3km");
    }

    #[test]
    fn reads_decimal_commas() {
        let west = region(NumberRegion::WesternEurope);
        assert_eq!(normalize("1.234,56", &west), "1234.56");
        assert_eq!(normalize("1, 5 + 1", &west), "1.5 + 1");
        assert_eq!(normalize("sum(1, 5)", &west), "sum(1, 5)");
        assert_eq!(normalize("1.23", &west), "1.23");
        assert_eq!(normalize("1 234,5", &region(NumberRegion::EasternEurope)), "1234.5");
    }
}
