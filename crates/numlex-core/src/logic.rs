//! Assignments, comparisons, `and`/`or`/`not` and conditionals.

use crate::answer::Answer;
use crate::functions;
use crate::line::{evaluate_named, Context};
use crate::names::{self, assignable, is_latin_identifier, Names, Value};
use crate::normalize::normalize;
use crate::number::NumericKind;
use crate::parser::{evaluate_typed, Scalar};
use crate::region::NumberFormat;
use crate::text::{has_word, trim};
use crate::tokenizer::{tokenize, Token};

/// Both sides of the first `=` that is not part of a comparison.
pub fn assignment(line: &str) -> Option<(&str, &str)> {
    let bytes = line.as_bytes();
    let at = line.bytes().enumerate().position(|(i, b)| {
        b == b'='
            && bytes.get(i + 1) != Some(&b'=')
            && !i.checked_sub(1).is_some_and(|k| matches!(bytes[k], b'!' | b'<' | b'>' | b'='))
    })?;
    Some((&line[..at], &line[at + 1..]))
}

pub fn is_assignment(line: &str) -> bool {
    assignment(line).is_some()
}

/// The name on the left of an assignment, if it is one.
pub fn assigned_name(line: &str) -> Option<String> {
    target_name(assignment(line)?.0)
}

fn target_name(left: &str) -> Option<String> {
    let word = trim(left);
    assignable(left).or_else(|| is_latin_identifier(word).then(|| word.to_owned()))
}

fn has_comparison(line: &str) -> bool {
    line.contains(['<', '>']) || ["==", "!=", "&&", "||"].iter().any(|op| line.contains(op))
}

/// A `!` with something after it; `5!` is not a negation.
fn has_negation(line: &str) -> bool {
    line.match_indices('!').any(|(i, _)| {
        let rest = &line[i + 1..];
        !rest.starts_with('=') && rest.contains(|c: char| !c.is_whitespace())
    })
}

fn has_truth_word(line: &str) -> bool {
    has_word(line, "true") || has_word(line, "false")
}

fn has_condition(line: &str) -> bool {
    ["if", "then", "else"].iter().all(|word| has_word(line, word))
}

fn has_logical_word(line: &str) -> bool {
    ["and", "or", "not"].iter().any(|word| has_word(line, word))
}

/// Boolean syntax whose words are not names of the user's own.
fn has_live_syntax(line: &str, names: &Names) -> bool {
    let free = |words: &[&str]| !words.iter().any(|w| names.contains(w));
    has_comparison(line)
        || has_negation(line)
        || (has_truth_word(line) && free(&["true", "false"]))
        || (has_condition(line) && free(&["if", "then", "else"]))
}

fn uses_boolean(line: &str, names: &Names) -> bool {
    names.find(line).iter().any(|m| matches!(m.entry.value, Value::Bool(_)))
}

pub fn has_boolean_shape(line: &str, names: &Names) -> bool {
    if has_live_syntax(line, names) {
        return true;
    }
    let found = names.find(line);
    let mut booleans = found.iter().filter(|m| matches!(m.entry.value, Value::Bool(_))).peekable();
    if booleans.peek().is_none() {
        return false;
    }
    let whole = names::key(line);
    line.contains(|c: char| c.is_ascii_digit() || "+-*/^(!<>=&|×÷".contains(c))
        || has_logical_word(line)
        || booleans.any(|m| names::key(&m.entry.name) == whole)
}

pub fn is_likely_boolean(line: &str, names: &Names) -> bool {
    has_comparison(line)
        || has_negation(line)
        || has_truth_word(line)
        || has_condition(line)
        || has_logical_word(line)
        || uses_boolean(line, names)
}

/// `None` when the line is not a boolean expression.
pub fn evaluate(line: &str, names: &Names, format: &NumberFormat) -> Option<Result<bool, String>> {
    let line = trim(line);
    let explicit = has_live_syntax(line, names) || has_logical_word(line);
    if line.is_empty() || !(explicit || uses_boolean(line, names)) {
        return None;
    }
    let failure = |message: String| explicit.then_some(Err(message));
    let invalid = || failure("Invalid expression".into());
    let (text, variables) = names.bind(line, Value::logical);
    let text = normalize(&text, format);
    if text.is_empty() {
        return invalid();
    }
    let tokens = match tokenize(&text, format) {
        Ok(tokens) => tokens,
        Err(error) => return failure(error.to_string()),
    };
    let is_readable = |word: &str| {
        let lower = word.to_lowercase();
        variables.contains_key(word)
            || ["true", "false", "not", "and", "or", "if", "then", "else"].contains(&lower.as_str())
            || functions::is_known(&lower)
    };
    if tokens.iter().any(|t| matches!(t, Token::Identifier(word) if !is_readable(word))) {
        return invalid();
    }
    match evaluate_typed(&text, &variables, format, None) {
        Ok(Scalar::Bool(b)) => Some(Ok(b)),
        Ok(_) => invalid(),
        Err(error) => failure(error.to_string()),
    }
}

/// `if a > b then x else y`, also with the same assignment in both branches.
pub fn conditional(line: &str, names: &mut Names, context: &Context) -> Option<Answer> {
    let line = trim(line);
    if line.starts_with("//") || line.starts_with('#') || !has_boolean_shape(line, names) {
        return None;
    }
    let (condition, then, otherwise) = split_conditional(line)?;
    let holds = match evaluate(condition, names, context.format)? {
        Ok(holds) => holds,
        Err(message) => return Some(Answer::error(message)),
    };
    let chosen = if holds { then } else { otherwise };
    let (Some(a), Some(b)) = (assignment(then), assignment(otherwise)) else {
        return Some(branch(chosen, names, context).unwrap_or_else(Answer::invalid));
    };
    let (Some(name), Some(other)) = (target_name(a.0), target_name(b.0)) else {
        return Some(Answer::error("Invalid assignment"));
    };
    if names::key(&name) != names::key(&other) {
        return Some(Answer::error("Conditional branches must assign the same name"));
    }
    if names.is_constant(&name) {
        return Some(Answer::error("Cannot assign to constant"));
    }
    let chosen = if holds { a.1 } else { b.1 };
    Some(match branch(chosen, names, context) {
        Some(Answer::Boolean(b)) => {
            names.set(&name, Value::Bool(b));
            Answer::Boolean(b)
        }
        Some(Answer::Number { value, unit: None, kind, fraction }) => {
            names.set(&name, Value::Scalar { value, kind, fraction });
            Answer::Variable { name, value, kind, fraction }
        }
        _ => Answer::invalid(),
    })
}

/// One branch, or the right side of a boolean assignment.
pub fn branch(text: &str, names: &Names, context: &Context) -> Option<Answer> {
    let (bound, variables) = names.bind(text, Value::logical);
    match evaluate_typed(&bound, &variables, context.format, context.random) {
        Ok(Scalar::Number(v, _)) if v.is_finite() => return Some(Answer::of_kind(v, NumericKind::Plain)),
        Ok(Scalar::Bool(b)) => return Some(Answer::Boolean(b)),
        _ => {}
    }
    let (value, code) = evaluate_named(text, names, context)?;
    code.is_none().then(|| Answer::of_kind(value, NumericKind::Plain))
}

/// The condition and both branches, split outside brackets.
fn split_conditional(line: &str) -> Option<(&str, &str, &str)> {
    let bytes = line.as_bytes();
    let word_at = |i: usize, word: &str| {
        let inside = |i: usize| bytes.get(i).is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
        let end = i + word.len();
        bytes.get(i..end).is_some_and(|b| b.eq_ignore_ascii_case(word.as_bytes()))
            && !inside(end)
            && !i.checked_sub(1).is_some_and(inside)
    };
    if !word_at(0, "if") {
        return None;
    }
    let mut depth = 0;
    let mut then = None;
    for i in 2..bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ if depth != 0 => {}
            _ if then.is_none() && word_at(i, "then") => then = Some(i),
            _ if word_at(i, "else") => {
                let then = then?;
                let parts = (trim(&line[2..then]), &line[then + 4..i], &line[i + 4..]);
                let filled = [parts.0, parts.1, parts.2].iter().all(|p| !trim(p).is_empty());
                return filled.then_some(parts);
            }
            _ => {}
        }
    }
    None
}
