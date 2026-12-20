//! Arithmetic with units: `5 km + 300 m`, `2 h × $30/h`, `1 h 30 min × 2`.

use crate::dates;
use crate::duration::{self, Part};
use crate::line::Context;
use crate::logic;
use crate::names::{Names, Value};
use crate::region::NumberFormat;
use crate::text::{is_number, trim};
use crate::units::{resolve_target, Family, Presentation, Quantity, Unit, UnitContext, UnitKind};
use crate::REFERENCE;
use std::ops::Range;

#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Number(f64),
    Quantity(Quantity),
    Unit(Unit),
    Op(char),
    /// Binds like a multiplication.
    Of,
    Open,
    Close,
    Percent,
    Word(String),
}

/// Tokens with their byte ranges.
pub type Tokens = Vec<(Token, Range<usize>)>;

const PREPOSITIONS: &[&str] = &["to", "in", "as", "per", "for", "at", "ppi"];

fn starts_unit(c: char) -> bool {
    c.is_alphabetic() || matches!(c, 'µ' | 'Ω' | '°')
}

fn compact_factor(c: char) -> Option<f64> {
    match c {
        'k' | 'K' => Some(1e3),
        'M' => Some(1e6),
        'G' => Some(1e9),
        'T' => Some(1e12),
        'P' => Some(1e15),
        _ => None,
    }
}

struct Scanner<'a> {
    line: &'a str,
    format: &'a NumberFormat,
    units: &'a UnitContext,
}

impl Scanner<'_> {
    fn at(&self, i: usize) -> Option<char> {
        self.line[i..].chars().next()
    }

    fn starts_number(&self, i: usize) -> bool {
        self.at(i).is_some_and(|c| is_number(c) || c == '.' || c == ',')
    }

    fn starts_unit(&self, i: usize) -> bool {
        self.at(i).is_some_and(starts_unit)
    }

    /// The word at `i`, which may hold digits and signs of its own: `cm²`.
    fn word(&self, i: usize) -> &str {
        let rest = &self.line[i..];
        let length = rest
            .char_indices()
            .find(|&(k, c)| !(starts_unit(c) || "²³-.".contains(c) || (k > 0 && is_number(c))))
            .map_or(rest.len(), |(k, _)| k);
        &rest[..length]
    }

    fn number(&self, start: usize) -> Option<(f64, usize)> {
        let decimal = if self.format.decimal_comma() { ',' } else { '.' };
        let is_group =
            |c: char| c != decimal && (c == self.format.grouping_separator || self.format.input_grouping.contains(&c));
        let digits = |mut i: usize| {
            while self.at(i).is_some_and(is_number) {
                i += self.at(i).map_or(0, char::len_utf8);
            }
            i
        };
        let mut i = start;
        let mut has_decimal = false;
        while let Some(c) = self.at(i) {
            if c == decimal {
                if std::mem::replace(&mut has_decimal, true) {
                    break;
                }
            } else if matches!(c, 'e' | 'E') {
                i += 1;
                i += usize::from(matches!(self.at(i), Some('+' | '-')));
                i = digits(i);
                break;
            } else if compact_factor(c).is_some() {
                // `5k` is for the money and number lanes.
                return None;
            } else if !is_number(c) {
                // The space in `5 km` is no separator, the one in `1 234 km` is.
                let next = i + c.len_utf8();
                if !is_group(c) || !self.at(next).is_some_and(is_number) {
                    break;
                }
            }
            i += c.len_utf8();
        }
        let text: String = self.line[start..i].chars().filter(|c| !is_group(*c)).collect();
        let mut value: f64 = text.replace(decimal, ".").parse().ok()?;
        if let Some(factor) = self.at(i).and_then(compact_factor) {
            value *= factor;
            i += 1;
        }
        value.is_finite().then_some((value, i))
    }

    fn duration(&self, start: usize) -> Option<(Quantity, usize)> {
        let mut parts = Vec::new();
        let mut is_glued = false;
        let mut end = start;
        let mut i = start;
        while self.starts_number(i) {
            let Some((value, after)) = self.number(i) else { break };
            let rest = &self.line[after..];
            let glued = Part::glued(rest, !parts.is_empty());
            is_glued |= glued.is_some();
            let spaced = || {
                let word = rest.strip_prefix(' ').map(|_| self.word(after + 1))?;
                Some((Part::named(word)?, 1 + word.len()))
            };
            let Some((part, length)) = glued.or_else(spaced) else { break };
            if part.unit(self.units).is_none() {
                break;
            }
            parts.push((value, part));
            end = after + length;
            i = self.line.len() - self.line[end..].trim_start_matches([' ', '\t']).len();
        }
        Some((duration::quantity(&parts, is_glued, self.units)?, end))
    }

    /// The longest run of words from `start` that names a unit: `nautical
    /// miles`, `kg*m/s²`. Takes the spaces after it.
    fn unit(&self, start: usize) -> Option<(Unit, usize)> {
        let mut text = String::new();
        let mut runs = Vec::new();
        let mut i = start;
        while self.starts_unit(i) {
            let word = self.word(i);
            if !text.is_empty() {
                text.push(' ');
            }
            text += word;
            i += word.len();
            runs.push((text.clone(), i));
            if let Some(op @ ('/' | '*')) = self.at(i) {
                let atom = self.line.len() - self.line[i + 1..].trim_start_matches(is_number).len();
                if !self.starts_unit(atom) {
                    break;
                }
                let word = self.word(atom);
                text.push(op);
                text += word;
                i = atom + word.len();
                runs.push((text.clone(), i));
            } else if self.at(i) == Some(' ') && self.starts_unit(i + 1) {
                i += 1;
            } else {
                break;
            }
            if text.chars().count() > 24 {
                break;
            }
        }
        runs.iter().rev().find_map(|(text, end)| {
            let unit = self.units.resolve_expression(text).filter(Unit::is_linear)?;
            Some((unit, self.line.len() - self.line[*end..].trim_start_matches(' ').len()))
        })
    }

    fn token(&self, i: usize) -> Option<(Token, usize)> {
        let c = self.at(i)?;
        if self.starts_number(i) {
            if let Some((quantity, end)) = self.duration(i) {
                return Some((Token::Quantity(quantity), end));
            }
            let (value, end) = self.number(i)?;
            if self.at(end) == Some(' ') && self.starts_unit(end + 1) {
                let word = self.word(end + 1);
                if let Some(factor) = single(word).and_then(compact_factor) {
                    let value = Some(value * factor).filter(|v| v.is_finite())?;
                    let after = end + 1 + word.len();
                    return Some((Token::Number(value), after + self.at(after).map_or(0, char::len_utf8)));
                }
                if let Some((unit, end)) = self.unit(end + 1) {
                    return Some((Token::Quantity(Quantity::new(value, unit)), end));
                }
            }
            return Some((Token::Number(value), end));
        }
        let single = match c {
            '+' | '-' | '*' | '/' | '^' => Token::Op(c),
            '×' => Token::Op('*'),
            '÷' => Token::Op('/'),
            '(' => Token::Open,
            ')' => Token::Close,
            '%' => Token::Percent,
            _ if starts_unit(c) => {
                let word = self.word(i);
                let unit = || self.units.resolve_token(word).filter(Unit::is_linear);
                let token = match word {
                    "of" => Token::Of,
                    _ if PREPOSITIONS.contains(&word) => Token::Word(word.to_owned()),
                    _ => unit().map_or_else(|| Token::Word(word.to_owned()), Token::Unit),
                };
                return Some((token, i + word.len()));
            }
            _ => return None,
        };
        Some((single, i + c.len_utf8()))
    }
}

fn single(word: &str) -> Option<char> {
    let mut chars = word.chars();
    chars.next().filter(|_| chars.next().is_none())
}

/// `None` when the line holds anything this lane cannot read.
pub fn tokenize(line: &str, format: &NumberFormat, units: &UnitContext) -> Option<Tokens> {
    let scanner = Scanner { line, format, units };
    let mut tokens = Tokens::new();
    let mut i = 0;
    while i < line.len() {
        if line[i..].starts_with([' ', '\t']) {
            i += 1;
            continue;
        }
        let (token, end) = scanner.token(i)?;
        tokens.push((token, i..end));
        i = end;
    }
    Some(tokens)
}

/// The longest name of a quantity among the words from `i`, and its length.
fn quantity_name<'a>(tokens: &Tokens, i: usize, names: &'a Names) -> Option<(&'a Quantity, usize)> {
    let mut name = String::new();
    let mut best = None;
    for (count, (token, _)) in tokens[i..].iter().take(4).enumerate() {
        let Token::Word(word) = token else { break };
        if PREPOSITIONS.contains(&word.to_lowercase().as_str()) {
            break;
        }
        if count > 0 {
            name.push(' ');
        }
        name += word;
        if let Some(Value::Quantity(q)) = names.get(&name).map(|e| &e.value) {
            best = Some((q, count + 1));
        }
    }
    best
}

struct Parser<'a> {
    tokens: &'a Tokens,
    names: &'a Names,
    at: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at).map(|(token, _)| token)
    }

    fn take(&mut self, token: &Token) -> bool {
        let found = self.peek() == Some(token);
        self.at += usize::from(found);
        found
    }

    fn sum(&mut self) -> Option<Quantity> {
        let mut left = self.product()?;
        loop {
            let subtract = match self.peek() {
                Some(Token::Op('+')) => false,
                Some(Token::Op('-')) => true,
                _ => return Some(left),
            };
            self.at += 1;
            left = add(&left, &self.product()?, subtract)?;
        }
    }

    fn product(&mut self) -> Option<Quantity> {
        let mut left = self.power()?;
        loop {
            let divide = match self.peek() {
                Some(Token::Op('*') | Token::Of) => false,
                Some(Token::Op('/')) => true,
                Some(Token::Word(word)) if word == "per" => true,
                _ => return Some(left),
            };
            self.at += 1;
            let right = self.power()?;
            let answer = if divide { left.divide(&right) } else { left.multiply(&right) };
            left = present(answer.ok()?, &[&left, &right]);
        }
    }

    fn power(&mut self) -> Option<Quantity> {
        let base = self.unary()?;
        if !self.take(&Token::Op('^')) {
            return Some(base);
        }
        let Some(&Token::Number(n @ (2.0 | 3.0))) = self.peek() else { return None };
        self.at += 1;
        Some(present(base.power(n as i32).ok()?, &[&base]))
    }

    fn unary(&mut self) -> Option<Quantity> {
        if !self.take(&Token::Op('-')) {
            return self.primary();
        }
        let operand = self.unary()?;
        let negative = Quantity::plain(-1.0);
        Some(present(negative.multiply(&operand).ok()?, &[&negative, &operand]))
    }

    fn primary(&mut self) -> Option<Quantity> {
        let token = self.peek()?.clone();
        self.at += 1;
        match token {
            Token::Number(v) if self.take(&Token::Percent) => {
                Some(Quantity { presentation: Presentation::Percent, ..Quantity::plain(v / 100.0) })
            }
            Token::Number(v) => Some(Quantity::plain(v)),
            Token::Quantity(q) => Some(q),
            Token::Unit(unit) => Some(Quantity::new(1.0, unit)),
            Token::Open => {
                let inner = self.sum()?;
                self.take(&Token::Close).then_some(inner)
            }
            Token::Word(word) if !PREPOSITIONS.contains(&word.as_str()) => {
                if let Some((q, count)) = quantity_name(self.tokens, self.at - 1, self.names) {
                    self.at += count - 1;
                    return Some(q.clone());
                }
                match &self.names.get(&word)?.value {
                    Value::Quantity(q) => Some(q.clone()),
                    Value::Scalar { value, .. } if value.is_finite() => Some(Quantity::plain(*value)),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

fn is_time(q: &Quantity) -> bool {
    q.unit.axis.is_none() && q.unit.dims() == duration::TIME
}

/// An answer in time units made of times reads as a duration.
fn present(q: Quantity, operands: &[&Quantity]) -> Quantity {
    let of_time = operands.iter().any(|o| is_time(o) || o.presentation == Presentation::Duration);
    let is_duration = is_time(&q) && duration::is_duration_unit(&q.unit.label) && of_time;
    let presentation = if is_duration { Presentation::Duration } else { Presentation::Standard };
    Quantity { presentation, ..q }
}

/// `5 km + 10%` adds a tenth of the distance.
fn add(a: &Quantity, b: &Quantity, subtract: bool) -> Option<Quantity> {
    let is_percent = |q: &Quantity| q.presentation == Presentation::Percent;
    if is_percent(b) && !is_percent(a) && a.unit.is_linear() {
        let value = a.value * if subtract { 1.0 - b.value } else { 1.0 + b.value };
        return value.is_finite().then(|| present(Quantity::new(value, a.unit.clone()), &[a]));
    }
    Some(present(a.add(b, subtract).ok()?, &[a, b]))
}

/// The line before its last ` to `, ` in ` or ` as `, and the target after it.
fn split_target(line: &str) -> (&str, Option<&str>) {
    let lower = line.to_ascii_lowercase();
    let Some(at) = [" to ", " in ", " as "].iter().filter_map(|word| lower.rfind(word)).max() else {
        return (line, None);
    };
    match trim(&line[at + 4..]) {
        "" => (line, None),
        target => (&line[..at], Some(target)),
    }
}

/// Whether the line is a calculation with units. A lone conversion
/// (`5 km to miles`) belongs to the conversion lane.
pub fn has_shape(line: &str, names: &Names, context: &Context) -> bool {
    if trim(line).is_empty() || matches!(dates::evaluate(line, context.today), Some(Ok(_))) {
        return false;
    }
    let (body, target) = split_target(line);
    let Some(tokens) = tokenize(body, context.format, context.units) else { return false };
    let is_quantity = |t: &Token| matches!(t, Token::Quantity(_));
    let is_duration =
        |t: &Token| matches!(t, Token::Quantity(q) if q.presentation == Presentation::Duration);
    let named = |i: usize| quantity_name(&tokens, i, names);
    if !(0..tokens.len()).any(|i| is_quantity(&tokens[i].0) || named(i).is_some()) {
        return false;
    }
    // The slash of `kg/m³` is part of a unit, not a division.
    let joins_units = |i: usize| {
        let side = |i: usize| matches!(tokens.get(i), Some((Token::Unit(_) | Token::Quantity(_), _)));
        let range = &tokens[i].1;
        !body[..range.start].ends_with(' ')
            && !body[range.end..].starts_with(' ')
            && i > 0
            && side(i - 1)
            && side(i + 1)
    };
    let is_operator = |i: usize| match &tokens[i].0 {
        Token::Op('*' | '/') if matches!(&body[tokens[i].1.clone()], "*" | "/") => !joins_units(i),
        Token::Op(_) | Token::Of => true,
        Token::Word(word) => word == "per",
        _ => false,
    };
    if (0..tokens.len()).any(is_operator) {
        return true;
    }
    let kinds: Vec<&Token> = tokens.iter().map(|(token, _)| token).collect();
    if target.is_some() {
        let is_name = named(0).is_some_and(|(_, count)| count == tokens.len());
        return is_name || kinds.iter().any(|t| is_duration(t));
    }
    match kinds[..] {
        [_] => true,
        [Token::Open, inner, Token::Close] => is_duration(inner),
        _ => false,
    }
}

pub fn evaluate(line: &str, names: &Names, context: &Context) -> Option<Quantity> {
    let (body, target) = split_target(line);
    let tokens = tokenize(body, context.format, context.units)?;
    let mut parser = Parser { tokens: &tokens, names, at: 0 };
    let source = parser.sum().filter(|_| parser.at == tokens.len())?;
    let Some(target) = target else { return Some(source) };
    let target = resolve_target(target, Some(&source), context.units, context.rates)?;
    let converted = source.converted(&target, context.rates).ok()?;
    Some(Quantity { presentation: Presentation::Standard, ..converted })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitSystem {
    Metric,
    Us,
    Uk,
}

/// Shows a lone typed quantity in the units of the user's country.
pub fn localized(q: Quantity, line: &str, context: &Context) -> Quantity {
    let local = || {
        let source = lone_quantity(line, context)?;
        if !source.unit.same_as(&q.unit) && source.value != q.value {
            return None;
        }
        let label = local_unit(&q.unit, context.local_units?, q.base_value()?)?;
        let target = crate::units::resolve_expression(label).filter(|u| !u.same_as(&q.unit))?;
        let value = crate::convert::convert_value(q.value, &q.unit, &target, context.rates)?;
        Some(Quantity::new(value, target))
    };
    local().unwrap_or(q)
}

/// A line that is one quantity in a catalog unit, with an optional sign.
fn lone_quantity(line: &str, context: &Context) -> Option<Quantity> {
    let text = trim(line);
    let is_prose = text.starts_with('#') || text.starts_with("//") || logic::is_assignment(line);
    if is_prose || line.contains(REFERENCE) || split_target(line).1.is_some() {
        return None;
    }
    let tokens = tokenize(line, context.format, context.units)?;
    let token = match &tokens[..] {
        [(token, _)] => token,
        [(Token::Op('+' | '-'), at), (token, _)] if at.start == 0 => token,
        _ => return None,
    };
    let Token::Quantity(q) = token else { return None };
    let label = &q.unit.label;
    let known = crate::units::catalog::resolve_token(label)?;
    let is_catalog_unit = !label.is_empty() && known == q.unit && context.units.custom(label).is_none();
    is_catalog_unit.then(|| q.clone())
}

fn local_unit(unit: &Unit, system: UnitSystem, base: f64) -> Option<&'static str> {
    use UnitSystem::{Metric, Uk, Us};
    let UnitKind::Factor(d, _) = unit.kind else { return None };
    let size = base.abs();
    let pick = |steps: &[(f64, &'static str)], last| {
        Some(steps.iter().find(|(limit, _)| size < *limit).map_or(last, |(_, label)| *label))
    };
    if unit.family == Family::Density {
        return Some(if system == Us { "lb/ft³" } else { "kg/m³" });
    }
    if unit.family != Family::None {
        return None;
    }
    match ((d.l, d.m, d.t, d.a, d.i), system) {
        ((1, 0, 0, 0, 0), Metric) => pick(&[(0.01, "mm"), (1.0, "cm"), (1000.0, "m")], "km"),
        ((1, 0, 0, 0, 0), Us) => pick(&[(0.3048, "in"), (1609.344, "ft")], "mi"),
        ((1, 0, 0, 0, 0), Uk) => pick(&[(1.0, "cm"), (1609.344, "m")], "mi"),
        ((0, 1, 0, 0, 0), Us) => pick(&[(0.45359237, "oz")], "lb"),
        ((0, 1, 0, 0, 0), _) => pick(&[(1.0, "g")], "kg"),
        ((3, 0, 0, 0, 0), Metric) => pick(&[(0.001, "ml")], "L"),
        ((3, 0, 0, 0, 0), Us) => pick(&[(0.003785411784, "fl oz")], "gal"),
        ((3, 0, 0, 0, 0), Uk) => pick(&[(0.00454609, "uk fl oz")], "uk gal"),
        ((2, 0, 0, 0, 0), Metric) => pick(&[(0.01, "cm²"), (1_000_000.0, "m²")], "km²"),
        ((2, 0, 0, 0, 0), Us) => pick(&[(0.09290304, "in²"), (2_589_988.110336, "ft²")], "mi²"),
        ((2, 0, 0, 0, 0), Uk) => pick(&[(0.01, "cm²"), (2_589_988.110336, "m²")], "mi²"),
        ((1, 0, -1, 0, 0), _) => Some(if system == Metric { "km/h" } else { "mph" }),
        ((1, 0, -2, 0, 0), _) => Some(if system == Us { "ft/s²" } else { "m/s²" }),
        ((-1, 1, -2, 0, 0), _) => Some(if system == Us { "psi" } else { "kPa" }),
        _ => None,
    }
}
