//! Character classes and word scanning shared by the lanes.

use std::ops::Range;
use unicode_normalization::UnicodeNormalization;

/// Spaces and tabs, but not line breaks.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

pub fn trim(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// Combining marks, which belong to the letter before them.
pub fn is_mark(c: char) -> bool {
    unicode_normalization::char::is_combining_mark(c)
}

/// Lower case in one Unicode form, for comparing words.
pub fn fold(s: &str) -> String {
    if s.is_ascii() { s.to_ascii_lowercase() } else { s.to_lowercase().nfc().collect() }
}

/// Han numerals. Swift counts them as numbers, the standard library does not.
const HAN_NUMERALS: &str = "㐅㒃㠪㭍一七万三两九二五亖京亿什仟仨伍佰俩倆億兆兩八六十千卄卅卌叁参參叄四壱壹幺廾廿弌弍弎\
    弐拐拾捌柒洞漆玖百皕秭肆萬貮貳贰鈎钩阡陆陌陸零\u{f96b}\u{f973}\u{f978}\u{f9b2}\u{f9d1}\u{f9d3}\u{f9fd}";

/// Digits and every other sign with a numeric value: `²`, `½`, `三`.
pub fn is_number(c: char) -> bool {
    c.is_ascii_digit() || (!c.is_ascii() && (c.is_numeric() || HAN_NUMERALS.contains(c)))
}

pub fn has_number(s: &str) -> bool {
    s.contains(is_number)
}

/// Digits, arithmetic signs or an opening bracket.
pub fn has_arithmetic(s: &str) -> bool {
    s.contains(|c: char| c.is_ascii_digit() || "+-*/^(×÷".contains(c))
}

/// Superscripts, fractions and circled numbers, which end a word.
fn is_numeric_sign(c: char) -> bool {
    matches!(c, '²' | '³' | '¹' | '¼'..='¾' | '⁰'..='₉' | '⅐'..='⅟' | '↉' | '①'..='⒛' | '⓪'..='⓿' | '❶'..='➓')
}

fn continues_word(c: char) -> bool {
    c.is_alphanumeric() && !is_numeric_sign(c) || c == '_' || is_mark(c)
}

/// Words that start with a Latin letter or `_`.
pub fn words(line: &str) -> Vec<Range<usize>> {
    scan_words(line, false)
}

/// The same, except that a letter glued to a digit starts no word.
pub fn words_apart_from_digits(line: &str) -> Vec<Range<usize>> {
    scan_words(line, true)
}

fn scan_words(line: &str, not_after_digit: bool) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    for (i, c) in line.char_indices() {
        let inside = found.last().is_some_and(|w| i < w.end);
        let glued = not_after_digit && line[..i].ends_with(|c: char| c.is_ascii_digit());
        if inside || glued || !(c.is_ascii_alphabetic() || c == '_') {
            continue;
        }
        let rest = &line[i..];
        found.push(i..i + rest.find(|c| !continues_word(c)).unwrap_or(rest.len()));
    }
    found
}

/// The first `word` standing alone, in any case.
pub fn find_word(line: &str, word: &str) -> Option<Range<usize>> {
    let bytes = line.as_bytes();
    let inside = |i: usize| bytes.get(i).is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
    (0..(bytes.len() + 1).saturating_sub(word.len()))
        .map(|i| i..i + word.len())
        .find(|r| {
            bytes[r.clone()].eq_ignore_ascii_case(word.as_bytes())
                && !inside(r.end)
                && !r.start.checked_sub(1).is_some_and(inside)
        })
}

pub fn has_word(line: &str, word: &str) -> bool {
    find_word(line, word).is_some()
}

/// Strips `prefix` in any case.
pub fn strip_prefix<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &s[prefix.len()..])
}
