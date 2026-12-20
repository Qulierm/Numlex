//! Exact 64-bit integers: hex, binary and octal literals, bitwise operators,
//! base conversions. Everything checks for overflow; nothing wraps.

use crate::answer::Answer;
use crate::format::round_result;
use crate::functions;
use crate::names::{is_latin_identifier, Names, Value};
use crate::normalize::normalize;
use crate::region::NumberFormat;
use crate::text::{find_word, has_word, is_number, trim};
use crate::REFERENCE;
use std::collections::HashMap;

const BASE_FUNCTIONS: &[(&str, u32)] = &[("int", 10), ("bin", 2), ("oct", 8), ("hex", 16)];

fn base_function(name: &str) -> Option<u32> {
    let name = name.to_lowercase();
    BASE_FUNCTIONS.iter().find(|(n, _)| *n == name).map(|(_, radix)| *radix)
}

/// The base a word names: `hex`, `base16`.
pub fn radix_named(word: &str) -> Option<u32> {
    match word.to_lowercase().as_str() {
        "decimal" | "base10" => Some(10),
        "binary" | "base2" => Some(2),
        "octal" | "base8" => Some(8),
        "hex" | "hexadecimal" | "base16" => Some(16),
        _ => None,
    }
}

/// `0xFF`, `-0b101`, `1234`.
pub fn format_integer(value: i64, radix: u32) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let magnitude = value.unsigned_abs();
    match radix {
        2 => format!("{sign}{magnitude:#b}"),
        8 => format!("{sign}{magnitude:#o}"),
        16 => format!("{sign}0x{magnitude:X}"),
        _ => format!("{sign}{magnitude}"),
    }
}

/// `0xFF_FF` with the base of its prefix. An underscore stands between digits.
fn read_literal(text: &str) -> Option<(i64, u32)> {
    let (radix, digits) = match text.get(..2).map(str::to_ascii_lowercase).as_deref() {
        Some("0b") => (2, &text[2..]),
        Some("0o") => (8, &text[2..]),
        Some("0x") => (16, &text[2..]),
        _ => (10, text),
    };
    let separated = digits.split('_').all(|run| !run.is_empty());
    let plain = digits.chars().all(|c| c == '_' || c.is_digit(radix));
    if !separated || !plain || digits.len() > 100 {
        return None;
    }
    Some((i64::from_str_radix(&digits.replace('_', ""), radix).ok()?, radix))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Term {
    Int(i64),
    Real(f64),
    Bool(bool),
}

impl Term {
    fn boolean(self) -> Option<bool> {
        match self {
            Term::Bool(b) => Some(b),
            _ => None,
        }
    }

    fn integer(self) -> Option<i64> {
        match self {
            Term::Int(i) => Some(i),
            Term::Real(d) if d == d.round() && d.abs() <= 9_007_199_254_740_992.0 => Some(d as i64),
            _ => None,
        }
    }

    fn real(self) -> Option<f64> {
        match self {
            Term::Int(i) => Some(i as f64),
            Term::Real(d) => Some(d),
            Term::Bool(_) => None,
        }
    }
}

fn real(value: f64) -> Option<Term> {
    value.is_finite().then_some(Term::Real(value))
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Int(i64, u32),
    Real(f64),
    Word(String),
    Op(&'static str),
}

const OPERATORS: &[&str] = &[
    "==", "!=", "<=", ">=", "<<", ">>", "&&", "||", "(", ")", "+", "-", "*", "/", "%", "^", "<",
    ">", "=", "!", "&", "|", ",",
];

fn tokenize(text: &str) -> Option<Vec<Token>> {
    let mut tokens = Vec::new();
    let mut rest = text.trim_start();
    while let Some(c) = rest.chars().next() {
        let run = |accepts: &dyn Fn(char) -> bool| rest.find(|c| !accepts(c)).unwrap_or(rest.len());
        let length;
        if let Some(op) = OPERATORS.iter().find(|op| rest.starts_with(**op)) {
            length = op.len();
            tokens.push(Token::Op(op));
        } else if c == '×' || c == '÷' {
            length = c.len_utf8();
            tokens.push(Token::Op(if c == '×' { "*" } else { "/" }));
        } else if is_number(c) || c == '.' {
            let digits = match rest.as_bytes().get(1) {
                _ if c != '0' => "",
                Some(b'x' | b'X') => "0123456789abcdefABCDEF_",
                Some(b'o' | b'O') => "01234567_",
                Some(b'b' | b'B') => "01_",
                _ => "",
            };
            length = if digits.is_empty() {
                run(&|c| is_number(c) || c == '.' || c == '_')
            } else {
                2 + rest[2..].find(|c| !digits.contains(c)).unwrap_or(rest.len() - 2)
            };
            tokens.push(read_number(&rest[..length])?);
        } else if c.is_alphabetic() || c == '_' {
            length = run(&functions::is_ident_char);
            tokens.push(Token::Word(rest[..length].to_owned()));
        } else {
            return None;
        }
        rest = rest[length..].trim_start();
    }
    Some(tokens)
}

fn read_number(text: &str) -> Option<Token> {
    let Some((whole, fraction)) = text.split_once('.') else {
        return read_literal(text).map(|(value, radix)| Token::Int(value, radix));
    };
    if fraction.is_empty() {
        return None;
    }
    let value: f64 = format!("{whole}.{}", fraction.replace('_', "")).parse().ok()?;
    value.is_finite().then_some(Token::Real(value))
}

/// Names the expression can read, each integer with its base.
type Table = HashMap<String, (Term, u32)>;

struct Parser<'a> {
    tokens: Vec<Token>,
    names: &'a Table,
    at: usize,
    /// The first base other than ten on the line: the answer is shown in it.
    radix: Option<u32>,
}

impl Parser<'_> {
    fn op(&self) -> &'static str {
        match self.tokens.get(self.at) {
            Some(Token::Op(op)) => op,
            _ => "",
        }
    }

    fn take(&mut self, op: &str) -> bool {
        let found = self.op() == op;
        self.at += usize::from(found);
        found
    }

    /// One of the operators at the cursor.
    fn take_any(&mut self, ops: &[&'static str]) -> Option<&'static str> {
        ops.iter().find(|op| self.take(op)).copied()
    }

    /// A keyword, unless it is a name of the user's own.
    fn keyword(&mut self, word: &str) -> bool {
        let found = matches!(self.tokens.get(self.at),
            Some(Token::Word(w)) if w.eq_ignore_ascii_case(word) && !self.names.contains_key(w));
        self.at += usize::from(found);
        found
    }

    fn note(&mut self, radix: u32) {
        if radix != 10 {
            self.radix.get_or_insert(radix);
        }
    }

    fn conditional(&mut self) -> Option<Term> {
        if !self.keyword("if") {
            return self.either();
        }
        let condition = self.either()?;
        let then = self.keyword("then").then(|| self.conditional())??;
        let otherwise = self.keyword("else").then(|| self.conditional())??;
        Some(if condition.boolean()? { then } else { otherwise })
    }

    fn either(&mut self) -> Option<Term> {
        let mut left = self.both()?;
        loop {
            if self.take("||") {
                let right = self.both()?;
                left = Term::Bool(left.boolean()? || right.boolean()?);
            } else if self.keyword("or") {
                left = match (left, self.both()?) {
                    (Term::Bool(a), Term::Bool(b)) => Term::Bool(a || b),
                    (Term::Int(a), Term::Int(b)) => Term::Int(a | b),
                    _ => return None,
                };
            } else {
                return Some(left);
            }
        }
    }

    fn both(&mut self) -> Option<Term> {
        let mut left = self.bit_or()?;
        loop {
            if self.take("&&") {
                let right = self.bit_or()?;
                left = Term::Bool(left.boolean()? && right.boolean()?);
            } else if self.keyword("and") {
                left = match (left, self.bit_or()?) {
                    (Term::Bool(a), Term::Bool(b)) => Term::Bool(a && b),
                    (Term::Int(a), Term::Int(b)) => Term::Int(a & b),
                    _ => return None,
                };
            } else {
                return Some(left);
            }
        }
    }

    fn bit_or(&mut self) -> Option<Term> {
        let mut left = self.bit_xor()?;
        while self.take("|") {
            left = Term::Int(left.integer()? | self.bit_xor()?.integer()?);
        }
        Some(left)
    }

    fn bit_xor(&mut self) -> Option<Term> {
        let mut left = self.bit_and()?;
        while self.keyword("xor") {
            left = Term::Int(left.integer()? ^ self.bit_and()?.integer()?);
        }
        Some(left)
    }

    fn bit_and(&mut self) -> Option<Term> {
        let mut left = self.comparison()?;
        while self.take("&") {
            left = Term::Int(left.integer()? & self.comparison()?.integer()?);
        }
        Some(left)
    }

    fn comparison(&mut self) -> Option<Term> {
        let mut left = self.shift()?;
        while let Some(op) = self.take_any(&["==", "!=", "<=", ">=", "<", ">"]) {
            let right = self.shift()?;
            left = Term::Bool(match op {
                "==" | "!=" => {
                    let same = match (left, right) {
                        (Term::Int(a), Term::Int(b)) => a == b,
                        (Term::Bool(a), Term::Bool(b)) => a == b,
                        (Term::Real(a), Term::Real(b)) => a == b,
                        _ => return None,
                    };
                    same == (op == "==")
                }
                _ => {
                    let (a, b) = (left.integer()?, right.integer()?);
                    match op {
                        "<" => a < b,
                        "<=" => a <= b,
                        ">" => a > b,
                        _ => a >= b,
                    }
                }
            });
        }
        Some(left)
    }

    fn shift(&mut self) -> Option<Term> {
        let mut left = self.sum()?;
        while let Some(op) = self.take_any(&["<<", ">>"]) {
            let (a, by) = (left.integer()?, self.sum()?.integer()?);
            let by = u32::try_from(by).ok().filter(|by| *by < 64)?;
            left = Term::Int(if op == ">>" {
                a >> by
            } else if i64::BITS - a.leading_zeros() + by <= i64::BITS {
                a << by
            } else {
                return None;
            });
        }
        Some(left)
    }

    fn sum(&mut self) -> Option<Term> {
        let mut left = self.product()?;
        while let Some(op) = self.take_any(&["+", "-"]) {
            let right = self.product()?;
            left = match (left.integer(), right.integer()) {
                (Some(a), Some(b)) if op == "+" => Term::Int(a.checked_add(b)?),
                (Some(a), Some(b)) => Term::Int(a.checked_sub(b)?),
                _ if op == "+" => real(left.real()? + right.real()?)?,
                _ => real(left.real()? - right.real()?)?,
            };
        }
        Some(left)
    }

    fn product(&mut self) -> Option<Term> {
        let mut left = self.power()?;
        while let Some(op) = self.take_any(&["*", "/", "%"]) {
            let right = self.power()?;
            left = match (op, left.integer(), right.integer()) {
                ("*", Some(a), Some(b)) => Term::Int(a.checked_mul(b)?),
                ("/", Some(a), Some(b)) if a.checked_rem(b)? == 0 => Term::Int(a / b),
                ("/", Some(a), Some(b)) => real(a as f64 / b as f64)?,
                ("%", a, b) => Term::Int(a?.checked_rem(b?)?),
                ("*", ..) => real(left.real()? * right.real()?)?,
                _ => real(left.real()? / right.real().filter(|b| *b != 0.0)?)?,
            };
        }
        Some(left)
    }

    fn power(&mut self) -> Option<Term> {
        let base = self.unary()?;
        if !self.take("^") {
            return Some(base);
        }
        let exponent = self.power()?;
        match (base.integer(), exponent.integer()) {
            (Some(a), Some(b)) if b >= 0 => {
                let b = u32::try_from(b).ok().filter(|b| *b < 64)?;
                a.checked_pow(b).map(Term::Int)
            }
            _ => real(base.real()?.powf(exponent.real()?)),
        }
    }

    fn unary(&mut self) -> Option<Term> {
        if self.take("+") {
            return self.unary();
        }
        if !self.take("-") {
            return self.primary();
        }
        match self.unary()? {
            Term::Int(i) => i.checked_neg().map(Term::Int),
            Term::Real(d) => Some(Term::Real(-d)),
            // The sign of a boolean is dropped, and an operand must follow.
            Term::Bool(_) => self.primary(),
        }
    }

    fn primary(&mut self) -> Option<Term> {
        if self.take("(") {
            let inner = self.conditional()?;
            return self.take(")").then_some(inner);
        }
        if self.keyword("true") {
            return Some(Term::Bool(true));
        }
        if self.keyword("false") {
            return Some(Term::Bool(false));
        }
        let token = self.tokens.get(self.at)?.clone();
        self.at += 1;
        match token {
            Token::Int(value, radix) => {
                self.note(radix);
                Some(Term::Int(value))
            }
            Token::Real(value) => Some(Term::Real(value)),
            Token::Word(name) if matches!(self.op(), "(" | ")") => self.call(&name),
            Token::Word(name) => {
                let (value, radix) = *self.names.get(&name)?;
                self.note(radix);
                Some(value)
            }
            Token::Op(_) => None,
        }
    }

    fn call(&mut self, name: &str) -> Option<Term> {
        let name = name.to_lowercase();
        let base = base_function(&name);
        if base.is_none() && !functions::is_known(&name) {
            return None;
        }
        self.at += 1;
        let mut arguments = vec![self.product()?];
        while self.take(",") {
            arguments.push(self.product()?);
        }
        if !self.take(")") {
            return None;
        }
        let arguments: Vec<f64> = arguments.into_iter().map(Term::real).collect::<Option<_>>()?;
        let Some(base) = base else {
            return real(functions::evaluate(&name, &arguments, None).ok()?);
        };
        let [value] = arguments[..] else { return None };
        if value != value.round() || !(i64::MIN as f64..-(i64::MIN as f64)).contains(&value) {
            return None;
        }
        self.note(base);
        Some(Term::Int(value as i64))
    }
}

/// `255 in hex`, `0xFF as base 10`: the expression and the base asked for.
pub fn base_phrase(line: &str) -> Option<(&str, u32)> {
    let mut found = None;
    for keyword in ["as", "in", "to"] {
        for at in 0..line.len() {
            let Some(head) = line.get(..at) else { continue };
            let Some(tail) = line.get(at..).and_then(|s| crate::text::strip_prefix(s, keyword)) else { continue };
            if !head.is_empty() && !head.ends_with([' ', '\t']) {
                continue;
            }
            let tail = trim(tail);
            let numbered = || {
                let n = crate::text::strip_prefix(tail, "base")?;
                let n: u32 = trim(n.strip_prefix(' ')?).parse().ok()?;
                [2, 8, 10, 16].contains(&n).then_some(n)
            };
            if let Some(radix) = radix_named(tail).or_else(numbered) {
                found = Some((trim(head), radix));
            }
        }
    }
    found.filter(|(expression, _)| !expression.is_empty())
}

fn has_operand(line: &str, names: &Names) -> bool {
    line.contains(|c: char| c.is_ascii_digit() || c == REFERENCE) || !names.find(line).is_empty()
}

/// Syntax only this lane has: base literals and functions, bitwise operators,
/// `in hex`.
pub fn is_integer_syntax(line: &str, names: &Names) -> bool {
    let bytes = line.as_bytes();
    let lower = line.to_ascii_lowercase();
    let literal = lower.as_bytes().windows(3).any(|w| match w {
        [b'0', b'x', d] => d.is_ascii_hexdigit() || *d == b'_',
        [b'0', b'b', d] => matches!(d, b'0' | b'1' | b'_'),
        [b'0', b'o', d] => d.is_ascii_digit() || *d == b'_',
        _ => false,
    });
    let called = |name: &str| {
        lower.match_indices(name).any(|(i, _)| lower[i + name.len()..].trim_start().starts_with('('))
    };
    if literal || BASE_FUNCTIONS.iter().any(|(name, _)| called(name)) || base_phrase(line).is_some() {
        return true;
    }
    let is_bit = |i: usize| bytes.get(i).is_some_and(|b| matches!(b, b'&' | b'|'));
    let single = (0..bytes.len())
        .any(|i| is_bit(i) && !is_bit(i + 1) && !i.checked_sub(1).is_some_and(is_bit));
    (single || line.contains("<<") || line.contains(">>") || has_word(line, "xor"))
        && has_operand(line, names)
}

/// `and` or `or` between operands, or an integer name.
fn may_be_integer(line: &str, names: &Names) -> bool {
    ["and", "or"].iter().any(|word| {
        find_word(line, word).is_some_and(|at| {
            starts_operand(line[..at.start].trim_end(), names) && starts_operand(line[at.end..].trim_start(), names)
        })
    }) || names.entries().iter().any(|e| matches!(e.value, Value::Integer { .. }) && line.contains(&e.name))
}

fn starts_operand(text: &str, names: &Names) -> bool {
    let text = trim(text);
    let Some(c) = text.chars().next() else { return false };
    if c == REFERENCE || is_number(c) || "+-*/^%<>=!(".contains(c) {
        return true;
    }
    if !c.is_alphabetic() && c != '_' {
        return false;
    }
    let word = &text[..text.find(|c| !functions::is_ident_char(c)).unwrap_or(text.len())];
    base_function(word).is_some()
        || ["true", "false", "if"].contains(&word.to_lowercase().as_str())
        || names.contains(word)
}

fn table(names: &Names) -> Table {
    let term = |value: &Value| match value {
        Value::Integer { value, radix } => Some((Term::Int(*value), *radix)),
        Value::Scalar { value, .. } if value.is_finite() => {
            Some((Term::Real(*value).integer().map_or(Term::Real(*value), Term::Int), 10))
        }
        Value::Bool(b) => Some((Term::Bool(*b), 10)),
        Value::Money { value, .. } if value.is_finite() => Some((Term::Real(*value), 10)),
        _ => None,
    };
    names.entries().iter().filter_map(|e| Some((e.name.clone(), term(&e.value)?))).collect()
}

/// The base of a call that is the whole expression: `hex(12)`.
fn outer_call(text: &str) -> Option<u32> {
    let (name, inside) = text.split_once('(')?;
    let name = trim(name);
    let radix = base_function(name)?;
    let mut depth = 1;
    let close = inside.bytes().position(|b| {
        depth += i32::from(b == b'(') - i32::from(b == b')');
        depth == 0
    })?;
    (close + 1 == inside.len()).then_some(radix)
}

fn run(text: &str, names: &Names, target: Option<u32>) -> Option<Answer> {
    let table = table(names);
    let tokens = tokenize(text).filter(|t| !t.is_empty())?;
    let mut parser = Parser { tokens, names: &table, at: 0, radix: None };
    let value = parser.conditional()?;
    if parser.at != parser.tokens.len() {
        return None;
    }
    Some(match value {
        Term::Bool(b) => Answer::Boolean(b),
        Term::Real(d) => Answer::number(round_result(d), None),
        Term::Int(value) => {
            let shown = || if value < 0 { None } else { outer_call(text).or(parser.radix) };
            Answer::Integer { value, radix: target.or_else(shown).unwrap_or(10) }
        }
    })
}

/// `None` leaves the line to the other lanes.
pub fn evaluate(line: &str, names: &Names, format: &NumberFormat) -> Option<Answer> {
    if line.contains(['°', '′', '″']) {
        return None;
    }
    let named = |text: &str| match names.get(text).map(|e| &e.value) {
        Some(Value::Integer { value, radix }) if is_latin_identifier(text) => {
            Some(Answer::Integer { value: *value, radix: *radix })
        }
        _ => None,
    };
    if let Some(answer) = named(trim(line)) {
        return Some(answer);
    }
    let certain = is_integer_syntax(line, names);
    if !certain && !may_be_integer(line, names) {
        return None;
    }
    let answer = match base_phrase(line) {
        Some((expression, radix)) => run(expression, names, Some(radix)),
        None => {
            let text = normalize(trim(line), format);
            named(trim(&text)).or_else(|| run(&text, names, None))
        }
    };
    answer.or_else(|| certain.then(Answer::invalid))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_need_digits_between_underscores() {
        assert_eq!(read_literal("0xFF_FF"), Some((65535, 16)));
        assert_eq!(read_literal("1_000"), Some((1000, 10)));
        for bad in ["0x", "1__0", "_1", "1_", "0b12", "9223372036854775808"] {
            assert_eq!(read_literal(bad), None, "{bad}");
        }
    }

    #[test]
    fn formats_every_base() {
        assert_eq!(format_integer(-255, 16), "-0xFF");
        assert_eq!(format_integer(i64::MIN, 10), "-9223372036854775808");
        assert_eq!(format_integer(5, 2), "0b101");
        assert_eq!(format_integer(8, 8), "0o10");
    }
}
