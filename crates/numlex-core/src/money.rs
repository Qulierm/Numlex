//! Sentences about money: `lunch was $55 + 25% tip`, `$3k ÷ 5 people`.

use crate::currency::{self, amount_start};
use crate::format::{round_result, shortest};
use crate::functions;
use crate::names::{placeholder, Names, Value};
use crate::parser::{self, Scalar};
use crate::rates::Rates;
use crate::region::NumberFormat;
use crate::text::{has_arithmetic, has_number, trim, words_apart_from_digits};
use crate::units::{dims, resolve_expression};
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq)]
pub enum Money {
    Amount { value: f64, code: String },
    Malformed,
    RatesUnavailable,
    None,
}

/// Words that say what the money is for and take no part in the sum.
#[rustfmt::skip]
const NEUTRAL_WORDS: &[&str] = &[
    "was", "is", "lunch", "dinner", "breakfast", "earnings", "income", "salary", "people",
    "person", "tip", "tips", "tax", "taxes", "sales", "total", "bill", "order", "cost", "price",
    "item", "items", "each", "spent", "paid", "got", "for", "the", "food", "material",
    "materials",
];

#[rustfmt::skip]
const TIME_WORDS: &[&str] = &[
    "s", "sec", "secs", "second", "seconds", "min", "mins", "minute", "minutes", "h", "hr",
    "hrs", "hour", "hours", "d", "day", "days", "w", "wk", "wks", "week", "weeks",
];

/// Seconds in each time word.
static SECONDS: LazyLock<HashMap<&str, f64>> = LazyLock::new(|| {
    let seconds = |word: &str| {
        let unit = resolve_expression(word).filter(|u| u.is_linear())?;
        (unit.dims() == dims(0, 0, unit.dims().t, 0, 0) && unit.dims().t != 0).then(|| unit.to_base())
    };
    TIME_WORDS.iter().filter_map(|word| Some((*word, seconds(word)?))).collect()
});

pub fn is_neutral(word: &str) -> bool {
    NEUTRAL_WORDS.contains(&word)
}

pub fn is_time_word(word: &str) -> bool {
    TIME_WORDS.contains(&word)
}

pub fn evaluate(line: &str, names: &Names, format: &NumberFormat, rates: &Rates) -> Money {
    let mentions = currency::mentions(line);
    let found = names.find(line);
    let named = || {
        found.iter().filter_map(|m| match &m.entry.value {
            Value::Money { value, code } if value.is_finite() => Some((m.range.start, code.to_uppercase())),
            _ => None,
        })
    };
    if mentions.is_empty() && !(named().next().is_some() && (has_arithmetic(line) || line.contains('%'))) {
        return Money::None;
    }
    // The answer is in the first currency on the line.
    let mut codes: Vec<(usize, String)> =
        mentions.iter().map(|m| (m.range.start, m.code.to_owned())).chain(named()).collect();
    codes.sort_by_key(|(at, _)| *at);
    let Some((_, anchor)) = codes.first().cloned() else { return Money::None };
    if functions::has_call_head(line) {
        return Money::Malformed;
    }

    let mut factors = HashMap::new();
    let is_mixed = codes.iter().any(|(_, code)| *code != anchor);
    if is_mixed {
        for (_, code) in &codes {
            let Some(factor) = currency::factor(code, &anchor, rates) else {
                return Money::RatesUnavailable;
            };
            factors.insert(code.clone(), factor);
        }
    }
    let mut variables = names.table(|value| value.amount().map(Scalar::plain));
    let mut factor_count = 0;
    let mut factor_name = |code: &str, variables: &mut parser::Variables| {
        let name = format!("{FACTOR}{factor_count}");
        factor_count += 1;
        variables.insert(name.clone(), Scalar::plain(factors.get(code).copied().unwrap_or(1.0)));
        name
    };

    let mut edits = Vec::new();
    for m in &mentions {
        let preceding_space = usize::from(!m.is_symbol && line[..m.range.start].ends_with(' '));
        if !is_mixed {
            edits.push((m.range.start - preceding_space..m.range.end, String::new()));
            continue;
        }
        let start = amount_start(line, m.amount_end);
        if start >= m.amount_end {
            return Money::Malformed;
        }
        let name = factor_name(m.code, &mut variables);
        edits.push((m.range.clone(), String::new()));
        edits.push((start..start, "(".into()));
        edits.push((m.amount_end..m.amount_end, format!(" * {name})")));
    }
    edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    let mut text = line.to_owned();
    for (range, replacement) in edits {
        text.replace_range(range, &replacement);
    }

    let found = names.find(&text);
    let mut replacements = Vec::new();
    for (i, m) in found.iter().enumerate() {
        let name = placeholder(i);
        variables.extend(m.entry.value.amount().map(|v| (name.clone(), Scalar::plain(v))));
        let replacement = match &m.entry.value {
            Value::Money { code, .. } if is_mixed => {
                let factor = factor_name(&code.to_uppercase(), &mut variables);
                format!("({name} * {factor})")
            }
            Value::Money { code, .. } if code.to_uppercase() != anchor => return Money::Malformed,
            _ => name,
        };
        replacements.push((m.range.clone(), replacement));
    }
    for (range, replacement) in replacements.into_iter().rev() {
        text.replace_range(range, &replacement);
    }

    let Some(text) = expand_time_rates(&text) else { return Money::Malformed };
    let mut kept = text.clone();
    for range in words_apart_from_digits(&text).into_iter().rev() {
        let word = &text[range.clone()];
        let lower = word.to_lowercase();
        if is_neutral(&lower) {
            let space = usize::from(text[..range.start].ends_with(' '));
            kept.replace_range(range.start - space..range.end, "");
            continue;
        }
        let is_unknown = lower != "of" && !variables.contains_key(word);
        let is_foreign = match names.get(word).map(|e| &e.value) {
            Some(Value::Money { code, .. }) => !is_mixed && !code.eq_ignore_ascii_case(&anchor),
            _ => false,
        };
        if is_unknown || is_foreign {
            return Money::Malformed;
        }
    }
    let text = trim(strip_full_stop(&kept));
    if !has_number(text) || (is_mixed && multiplies_money(text)) {
        return Money::Malformed;
    }
    match parser::evaluate(text, &variables, format, None) {
        Ok((value, _)) if value.is_finite() => Money::Amount { value: round_result(value), code: anchor },
        _ => Money::Malformed,
    }
}

/// The full stop that ends a sentence, but not the one in `5.`.
fn strip_full_stop(text: &str) -> &str {
    match text.strip_suffix('.') {
        Some(head) if !head.is_empty() && !head.ends_with(|c: char| c.is_ascii_digit()) => head,
        _ => text,
    }
}

/// `$30/h × 2 h`: turns every rate into a division by seconds and every
/// duration into seconds. `None` when the two do not pair up.
fn expand_time_rates(line: &str) -> Option<String> {
    let per = replace_times(line, |before| {
        let start = before.trim_end().len().checked_sub(3).filter(|_| before.ends_with(char::is_whitespace))?;
        let is_word = before.get(start..)?.trim_end().eq_ignore_ascii_case("per");
        let is_inside = before[..start].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        (is_word && !is_inside).then_some(start)
    });
    let slash = replace_times(&per.0, |before| before.trim_end().strip_suffix('/').map(str::len));
    let is_digit = |c: char| c.is_ascii_digit();
    let durations = replace_times(&slash.0, |before| {
        let number = before.trim_end();
        let whole = number.trim_end_matches(is_digit);
        let start = whole.strip_suffix('.').filter(|w| w.ends_with(is_digit)).unwrap_or(whole);
        let spaced = number.len() < before.len() && whole.len() < number.len();
        spaced.then(|| if start.len() < whole.len() { start.trim_end_matches(is_digit).len() } else { whole.len() })
    });
    (per.1 + slash.1 == durations.1).then_some(durations.0)
}

/// Replaces `<head> <time word>` where `head` finds the start of its part in
/// the text before the word. A head that is a number is kept as a factor.
fn replace_times(line: &str, head: impl Fn(&str) -> Option<usize>) -> (String, usize) {
    let mut out = String::new();
    let mut done = 0;
    let mut count = 0;
    for (i, c) in line.char_indices() {
        if i < done || !c.is_ascii_alphabetic() || line[..i].ends_with(|c: char| c.is_ascii_alphabetic()) {
            continue;
        }
        let rest = &line[i..];
        let length = rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest.len());
        let Some(seconds) = SECONDS.get(rest[..length].to_ascii_lowercase().as_str()) else { continue };
        let Some(start) = head(&line[done..i]).map(|at| done + at) else { continue };
        let seconds = shortest(*seconds).trim_end_matches(".0").to_owned();
        let number = line[start..i].trim_end();
        out += &line[done..start];
        out += &if number.starts_with(|c: char| c.is_ascii_digit()) {
            format!("({number} * {seconds})")
        } else {
            format!("/ {seconds}")
        };
        done = i + length;
        count += 1;
    }
    out += &line[done..];
    (out, count)
}

/// Names the exchange rates get inside a mixed-currency expression.
const FACTOR: &str = "__fx";

/// Whether two amounts are multiplied or divided: dollars times euros mean
/// nothing. Nor does money to a power.
fn multiplies_money(text: &str) -> bool {
    text.char_indices().any(|(i, c)| {
        let left = || operand_before(&text[..i]).contains(FACTOR);
        let right = || operand_after(&text[i + c.len_utf8()..]).contains(FACTOR);
        match c {
            '*' | '×' | '/' | '÷' => left() && right(),
            '^' => left() || right(),
            _ => false,
        }
    })
}

fn is_operand_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '.'
}

/// The bracketed group or the word next to an operator.
fn operand_before(text: &str) -> &str {
    let text = text.trim_end_matches([' ', '\t']);
    if !text.ends_with(')') {
        return &text[text.trim_end_matches(is_operand_char).len()..];
    }
    let mut depth = 0;
    let open = text.bytes().rposition(|b| {
        depth += i32::from(b == b')') - i32::from(b == b'(');
        depth == 0
    });
    open.map_or("", |at| &text[at..])
}

fn operand_after(text: &str) -> &str {
    let text = text.trim_start_matches([' ', '\t']);
    if !text.starts_with('(') {
        return &text[..text.len() - text.trim_start_matches(is_operand_char).len()];
    }
    let mut depth = 0;
    let close = text.bytes().position(|b| {
        depth += i32::from(b == b'(') - i32::from(b == b')');
        depth == 0
    });
    close.map_or("", |at| &text[..=at])
}
