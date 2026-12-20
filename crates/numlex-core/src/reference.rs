//! Linked answers: live references to the current result of another line.
//!
//! A reference is a U+FFFC marker in the sheet text plus sidecar metadata
//! pointing at a source line's stable ID. It always shows the source line's
//! current value; only sources strictly above the marker may resolve.

use crate::aggregate::{
    parse_aggregate_command, parse_inline_total, parse_tag_aggregate, resolve_aggregate_command,
    SheetAggregateState, TagAggregateState,
};
use crate::answer::Answer;
use crate::budget;
use crate::currency;
use crate::display::{
    integer as format_integer_display, is_currency_code, kinded as format_kinded,
    money as format_money_ctx, quantity as format_quantity_ctx,
};
use crate::dates;
use crate::duration::{self, Part};
use crate::format::{self, round_result};
use crate::geo::{
    self, GeoCoordinate, GeoEndpoint, GeoPresentation, Haversine,
};
use crate::functions;
use crate::integer;
use crate::line::{self, Context};
use crate::logic;
use crate::names::{self, Names, Value};
use crate::normalize::normalize;
use crate::number::{NumericKind, Rational};
use crate::parser::{self, Scalar, Variables};
use crate::random::RandomContext;
use crate::rates::Rates;
use crate::region::NumberFormat;
use crate::sheet::{
    self, LineResult, SheetLine, SheetLineAnalysis, SheetLineKind, SheetLineMetadata,
};
use crate::text::{self, trim};
use crate::units::{UnitContext, UnitKind};
use crate::REFERENCE;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

/// One live reference token's sidecar metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerReference {
    /// Stable ID of the source logical line.
    pub source_line_id: String,
    /// Remembered 1-based source line number, shown when the token breaks.
    pub label_line: usize,
    /// UTF-16 offset of the U+FFFC marker inside the sheet content.
    pub location: usize,
}

/// What a marker shows.
#[derive(Debug, Clone, PartialEq)]
pub enum TokenState {
    Active {
        value: f64,
        unit: Option<String>,
        display: String,
    },
    ActiveKinded {
        value: f64,
        unit: Option<String>,
        kind: NumericKind,
        fraction: Option<Rational>,
        display: String,
    },
    ActiveBool {
        value: bool,
        display: String,
    },
    ActiveInteger {
        value: i64,
        radix: u32,
        display: String,
    },
    /// A location answer: the token is a coordinate (a distance operand).
    ActiveCoordinate {
        coordinate: GeoCoordinate,
        place_name: String,
        country: Option<String>,
        display: String,
    },
    Broken {
        line: usize,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct TokenResolution {
    pub location: usize,
    pub state: TokenState,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSheet {
    pub lines: Vec<SheetLine>,
    pub tokens: Vec<TokenResolution>,
}

/// A token operand together with its semantic kind.
#[derive(Debug, Clone, PartialEq)]
struct Qty {
    v: f64,
    unit: Option<String>,
    kind: NumericKind,
    fraction: Option<Rational>,
    bool_value: Option<bool>,
    integer: Option<(i64, u32)>,
}

impl Qty {
    fn new(v: f64, unit: Option<String>, kind: NumericKind, fraction: Option<Rational>) -> Self {
        Qty {
            v,
            unit,
            kind,
            fraction,
            bool_value: None,
            integer: None,
        }
    }
}

/// The shared quantity-kind compatibility used by token algebra.
fn same_quantity_unit(a: Option<&str>, b: Option<&str>, units: &UnitContext) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            if a.eq_ignore_ascii_case(b) {
                return true;
            }
            let resolve = |label: &str| {
                units
                    .resolve_label(label)
                    .or_else(|| units.resolve_expression(label))
            };
            match (resolve(a), resolve(b)) {
                (Some(a), Some(b)) => a.axis == b.axis && a.same_quantity(&b),
                _ => false,
            }
        }
        _ => false,
    }
}

/// Converts between display labels without a rates table; currencies cannot
/// be converted here (their rate table belongs to conversion lines).
fn convert_quantity_unit(value: f64, from: &str, to: &str, units: &UnitContext) -> Option<f64> {
    if from.eq_ignore_ascii_case(to) {
        return Some(value);
    }
    let resolve = |label: &str| {
        units
            .resolve_label(label)
            .or_else(|| units.resolve_expression(label))
    };
    let (from, to) = (resolve(from)?, resolve(to)?);
    if matches!(from.kind, UnitKind::Currency(_)) || matches!(to.kind, UnitKind::Currency(_)) {
        return None;
    }
    crate::convert::convert_value(value, &from, &to, &Rates::default())
}

fn convert_currency_value(value: f64, from: &str, to: &str, rates: &Rates) -> Option<f64> {
    if from.eq_ignore_ascii_case(to) {
        return Some(value);
    }
    let rate = rates.rate(&from.to_ascii_uppercase(), &to.to_ascii_uppercase())?;
    let converted = value * rate;
    converted.is_finite().then_some(converted)
}

fn kept_kind(unit: Option<&str>, operands: &[NumericKind]) -> NumericKind {
    if unit.is_some_and(duration::is_duration_unit)
        && operands.contains(&NumericKind::Duration)
    {
        NumericKind::Duration
    } else {
        NumericKind::Plain
    }
}

// MARK: - Token expression parser

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenError {
    Invalid,
    IncompatibleUnits,
    DivisionByZero,
    RatesUnavailable,
}

#[derive(Debug, Clone)]
struct PercentExpr {
    q: Qty,
    /// Kept from the Swift grammar; the current combine rules read only the
    /// semantic kind.
    #[allow(dead_code)]
    pure_percent: bool,
}

struct TokenParser<'a> {
    line: &'a str,
    i: usize,
    quantities: &'a HashMap<String, Qty>,
    vars: &'a HashMap<String, f64>,
    format: &'a NumberFormat,
    rates: &'a Rates,
    units: &'a UnitContext,
}

fn char_at(s: &str, byte: usize) -> Option<char> {
    s.get(byte..)?.chars().next()
}

fn char_before(s: &str, byte: usize) -> Option<char> {
    s.get(..byte)?.chars().next_back()
}

fn ascii_digit(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_ascii_digit())
}

fn ascii_letter(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphabetic())
}

impl<'a> TokenParser<'a> {
    fn skip_ws(&mut self) {
        while let Some(c) = char_at(self.line, self.i) {
            if c == ' ' || c == '\t' {
                self.i += 1;
            } else {
                break;
            }
        }
    }

    fn next_char(&mut self) -> Option<char> {
        self.skip_ws();
        char_at(self.line, self.i)
    }

    fn evaluate(
        line: &'a str,
        quantities: &'a HashMap<String, Qty>,
        vars: &'a HashMap<String, f64>,
        format: &'a NumberFormat,
        rates: &'a Rates,
        units: &'a UnitContext,
    ) -> Result<Qty, TokenError> {
        let mut parser = TokenParser {
            line,
            i: 0,
            quantities,
            vars,
            format,
            rates,
            units,
        };
        let result = parser.parse_additive()?;
        parser.skip_ws();
        if parser.i == line.len() {
            Ok(result.q)
        } else {
            Err(TokenError::Invalid)
        }
    }

    fn parse_additive(&mut self) -> Result<PercentExpr, TokenError> {
        let mut left = self.parse_multiplicative()?;
        while let Some(c) = self.next_char() {
            if c == '+' {
                self.i += 1;
                let right = self.parse_multiplicative()?;
                left = self.combine(left, right, "+")?;
            } else if c == '-' {
                self.i += 1;
                let right = self.parse_multiplicative()?;
                left = self.combine(left, right, "-")?;
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self) -> Result<PercentExpr, TokenError> {
        let mut left = self.parse_primary()?;
        while let Some(c) = self.next_char() {
            if c == '×' || c == '*' {
                self.i += c.len_utf8();
                let right = self.parse_primary()?;
                left = self.combine(left, right, "*")?;
            } else if c == '/' || c == '÷' {
                self.i += c.len_utf8();
                let right = self.parse_primary()?;
                left = self.combine(left, right, "/")?;
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_primary(&mut self) -> Result<PercentExpr, TokenError> {
        if let Some(c) = self.next_char() {
            if c == '+' || c == '-' {
                let sign = if c == '+' { 1.0 } else { -1.0 };
                self.i += 1;
                let value = self.parse_primary()?;
                let v = value.q.v * sign;
                if !v.is_finite() {
                    return Err(TokenError::IncompatibleUnits);
                }
                return Ok(PercentExpr {
                    q: Qty {
                        v,
                        unit: value.q.unit,
                        kind: NumericKind::Plain,
                        fraction: None,
                        bool_value: None,
                        integer: None,
                    },
                    pure_percent: false,
                });
            }
        }
        self.skip_ws();
        if char_at(self.line, self.i) == Some(REFERENCE) {
            return Err(TokenError::Invalid);
        }
        let c = self.next_char().ok_or(TokenError::Invalid)?;
        if c == '(' {
            self.i += 1;
            let value = self.parse_additive()?;
            let closing = self.next_char().ok_or(TokenError::Invalid)?;
            if closing != ')' {
                return Err(TokenError::Invalid);
            }
            self.i += 1;
            return Ok(value);
        }
        if self.prefix_marker_starts() {
            let code = self.consume_prefix_marker()?;
            let value = self.parse_amount()?;
            return Ok(PercentExpr {
                q: Qty::new(value, Some(code), NumericKind::Plain, None),
                pure_percent: false,
            });
        }
        if c.is_ascii_digit() || c == '.' {
            if let Some(quantity) = self.duration_literal_ahead() {
                return Ok(PercentExpr {
                    q: quantity,
                    pure_percent: false,
                });
            }
            let n = self.parse_amount()?;
            let mut v = n;
            let mut pct = 0;
            while let Some(p) = self.next_char() {
                if p == '%' {
                    self.i += 1;
                    v /= 100.0;
                    pct += 1;
                } else {
                    break;
                }
            }
            if !v.is_finite() {
                return Err(TokenError::IncompatibleUnits);
            }
            if pct == 0 {
                if let Some(p) = self.next_char() {
                    if p == 'x' || p == 'X' {
                        let j = self.i + 1;
                        let after = char_at(self.line, j);
                        if j >= self.line.len() || !(ascii_letter(after) || ascii_digit(after)) {
                            self.i = j;
                            return Ok(PercentExpr {
                                q: Qty::new(v, None, NumericKind::Multiplier, None),
                                pure_percent: false,
                            });
                        }
                    }
                }
            }
            if pct == 0 {
                if let Some(code) = self.parse_postfix_marker() {
                    return Ok(PercentExpr {
                        q: Qty::new(v, Some(code), NumericKind::Plain, None),
                        pure_percent: false,
                    });
                }
            }
            if pct == 0 {
                if let Some(code) = self.parse_iso_annotation() {
                    return Ok(PercentExpr {
                        q: Qty::new(v, Some(code), NumericKind::Plain, None),
                        pure_percent: false,
                    });
                }
            }
            let kind = if pct > 0 {
                NumericKind::Percent
            } else {
                NumericKind::Plain
            };
            return Ok(PercentExpr {
                q: Qty::new(v, None, kind, None),
                pure_percent: pct > 0,
            });
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let mut j = self.i;
            while let Some(ch) = char_at(self.line, j) {
                if ch.is_ascii_alphanumeric() || ch == '_' {
                    j += 1;
                } else {
                    break;
                }
            }
            let word = &self.line[self.i..j];
            self.i = j;
            if let Some(quantity) = self.quantities.get(word).cloned() {
                let pure = quantity.kind == NumericKind::Percent;
                return Ok(PercentExpr {
                    q: quantity,
                    pure_percent: pure,
                });
            }
            let val = *self.vars.get(word).ok_or(TokenError::Invalid)?;
            if !val.is_finite() {
                return Err(TokenError::Invalid);
            }
            let mut v = val;
            let mut pct = 0;
            while let Some(p) = self.next_char() {
                if p == '%' {
                    self.i += 1;
                    v /= 100.0;
                    pct += 1;
                } else {
                    break;
                }
            }
            return Ok(PercentExpr {
                q: Qty::new(v, None, NumericKind::Plain, None),
                pure_percent: pct > 0,
            });
        }
        Err(TokenError::Invalid)
    }

    fn marker_at(&self, at: usize) -> Option<&'static str> {
        currency::marker_at(self.line, at)
    }

    fn prefix_marker_starts(&self) -> bool {
        let Some(marker) = self.marker_at(self.i) else {
            return false;
        };
        let end = self.i + marker.len();
        let after = char_at(self.line, end);
        if !(ascii_digit(after) || after == Some('.')) {
            return false;
        }
        if self.i == 0 {
            return true;
        }
        let before = char_before(self.line, self.i).unwrap();
        !before.is_ascii_digit() && before != '$' && !before.is_ascii_alphabetic()
    }

    fn consume_prefix_marker(&mut self) -> Result<String, TokenError> {
        let marker = self.marker_at(self.i).ok_or(TokenError::Invalid)?;
        let code = currency::code_for_marker(marker).ok_or(TokenError::Invalid)?;
        self.i += marker.len();
        Ok(code.to_owned())
    }

    fn parse_iso_annotation(&mut self) -> Option<String> {
        let save = self.i;
        self.skip_ws();
        if self.i >= self.line.len() || char_at(self.line, self.i) == Some('/') {
            self.i = save;
            return None;
        }
        let start = self.i;
        let mut j = self.i;
        while ascii_letter(char_at(self.line, j)) {
            j += 1;
        }
        if j - start != 3 {
            self.i = save;
            return None;
        }
        if let Some(after) = char_at(self.line, j) {
            if after.is_ascii_alphanumeric() || after == '_' {
                self.i = save;
                return None;
            }
        }
        let raw = &self.line[start..j];
        let Some(code) = currency::canonical_code(raw) else {
            self.i = save;
            return None;
        };
        self.i = j;
        Some(code.to_owned())
    }

    fn parse_postfix_marker(&mut self) -> Option<String> {
        let marker = self.marker_at(self.i)?;
        if self.i == 0 {
            return None;
        }
        let before = char_before(self.line, self.i).unwrap();
        let before_is_digit = before.is_ascii_digit();
        let mut before_is_suffix = false;
        if matches!(before, 'k' | 'm' | 'K' | 'M') && self.i >= 2 {
            if let Some(b) = char_before(self.line, self.i - before.len_utf8()) {
                before_is_suffix = b.is_ascii_digit() || b == '.';
            }
        }
        if !(before_is_digit || before_is_suffix) {
            return None;
        }
        let end = self.i + marker.len();
        let after = char_at(self.line, end).unwrap_or('\0');
        if after.is_ascii_digit() {
            return None;
        }
        if marker.chars().next().is_some_and(|c| c.is_alphabetic()) && after.is_ascii_alphabetic() {
            return None;
        }
        let code = currency::code_for_marker(marker)?;
        self.i = end;
        Some(code.to_owned())
    }

    fn three_group(&self, at: usize) -> bool {
        // The separator starts at `at`; the next three chars are ASCII digits
        // and the char after them is not a digit.
        let sep_len = char_at(self.line, at).map_or(0, char::len_utf8);
        let mut p = at + sep_len;
        for _ in 0..3 {
            match char_at(self.line, p) {
                Some(c) if c.is_ascii_digit() => p += 1,
                _ => return false,
            }
        }
        !ascii_digit(char_at(self.line, p))
    }

    fn parse_amount(&mut self) -> Result<f64, TokenError> {
        let bytes = self.line.as_bytes();
        let start = self.i;
        let mut j = start;
        let mut has_decimal = false;
        let group_glyphs: Vec<char> = if self.format.legacy {
            Vec::new()
        } else {
            std::iter::once(self.format.grouping_separator)
                .chain(self.format.input_grouping.iter().copied())
                .filter(|c| *c != '.' && *c != ',')
                .collect()
        };
        let mut group_dots: Vec<usize> = Vec::new();
        while j < bytes.len() {
            let Some(c) = char_at(self.line, j) else {
                break;
            };
            if c.is_ascii_digit() {
                j += 1;
            } else if j > start && !has_decimal && group_glyphs.contains(&c) && self.three_group(j)
            {
                j += c.len_utf8() + 3;
            } else if c == '.' {
                if has_decimal {
                    break;
                }
                if self.format.decimal_comma() && self.three_group(j) {
                    group_dots.push(j - start);
                    j += 4;
                } else {
                    has_decimal = true;
                    j += 1;
                }
            } else if c == ',' && ascii_digit(char_at(self.line, j + 1)) {
                if has_decimal {
                    break;
                }
                if self.format.decimal_comma() {
                    has_decimal = true;
                }
                j += 1;
            } else {
                break;
            }
        }
        if j == start {
            return Err(TokenError::Invalid);
        }
        let mut text = self.line[start..j].to_owned();
        for at in group_dots.into_iter().rev() {
            text.remove(at);
        }
        for glyph in &group_glyphs {
            text = text.replace(*glyph, "");
        }
        if self.format.decimal_comma() {
            text = text.replace(',', ".");
        } else {
            text = text.replace(',', "");
        }
        if let Some(c) = char_at(self.line, j) {
            if c == 'e' || c == 'E' {
                let mut k = j + 1;
                if matches!(char_at(self.line, k), Some('+' | '-')) {
                    k += 1;
                }
                let digits = k;
                while ascii_digit(char_at(self.line, k)) {
                    k += 1;
                }
                if k > digits && (k >= self.line.len() || !ascii_letter(char_at(self.line, k))) {
                    text.push_str(&self.line[j..k]);
                    j = k;
                }
            }
        }
        let n: f64 = text.parse().map_err(|_| TokenError::Invalid)?;
        if !n.is_finite() {
            return Err(TokenError::Invalid);
        }
        self.i = j;
        if j < self.line.len() {
            let c = char_at(self.line, j).unwrap();
            let multiplier = match c {
                'k' | 'K' => Some(1_000.0),
                'm' | 'M' => Some(1_000_000.0),
                _ => None,
            };
            if let Some(multiplier) = multiplier {
                let after = char_at(self.line, j + 1);
                if j + 1 >= self.line.len() || !(ascii_letter(after) || ascii_digit(after)) {
                    self.i = j + 1;
                    let v = n * multiplier;
                    if !v.is_finite() {
                        return Err(TokenError::IncompatibleUnits);
                    }
                    return Ok(v);
                }
            }
        }
        Ok(n)
    }

    fn duration_literal_ahead(&mut self) -> Option<Qty> {
        let mut k = self.i;
        let mut pairs: Vec<(f64, Part)> = Vec::new();
        let mut glued = false;
        let mut consumed = k;
        while k < self.line.len() {
            let mut text_number = String::new();
            let mut has_digits = false;
            let mut has_decimal = false;
            while let Some(c) = char_at(self.line, k) {
                if c.is_ascii_digit() {
                    text_number.push(c);
                    has_digits = true;
                    k += 1;
                } else if c == '.' && !has_decimal {
                    has_decimal = true;
                    text_number.push('.');
                    k += 1;
                } else {
                    break;
                }
            }
            if !has_digits {
                break;
            }
            let value: f64 = text_number.parse().ok().filter(|v: &f64| v.is_finite())?;
            let mut component: Option<(Part, usize)> = None;
            if let Some(c) = char_at(self.line, k) {
                if c.is_ascii_alphabetic() {
                    let rest = &self.line[k..];
                    if let Some((part, len)) = Part::glued(rest, !pairs.is_empty()) {
                        component = Some((part, k + len));
                        glued = true;
                    }
                }
            }
            if component.is_none() && char_at(self.line, k) == Some(' ') {
                let mut w = k + 1;
                while ascii_letter(char_at(self.line, w)) {
                    w += 1;
                }
                let word = &self.line[k + 1..w];
                if !word.is_empty() {
                    if let Some(part) = Part::named(word) {
                        component = Some((part, w));
                    }
                }
            }
            let Some((part, end)) = component else { break };
            pairs.push((value, part));
            consumed = end;
            k = end;
            let mut j = k;
            while matches!(char_at(self.line, j), Some(' ' | '\t')) {
                j += 1;
            }
            if ascii_digit(char_at(self.line, j)) {
                k = j;
            } else {
                break;
            }
        }
        if pairs.is_empty() {
            return None;
        }
        // A lone spaced component is a valid operand here.
        if pairs.len() < 2 && !glued {
            // accepted: `30 min`
        }
        let largest = pairs.iter().map(|(_, p)| *p).max()?;
        let unit = largest.unit(self.units)?;
        let seconds: f64 = pairs.iter().map(|(v, p)| v * p.seconds()).sum();
        let value = seconds / largest.seconds();
        if !value.is_finite() {
            return None;
        }
        self.i = consumed;
        let kind = if glued || pairs.len() >= 2 {
            NumericKind::Duration
        } else {
            NumericKind::Plain
        };
        Some(Qty::new(value, Some(unit.label), kind, None))
    }

    fn combine(&self, a: PercentExpr, b: PercentExpr, op: &str) -> Result<PercentExpr, TokenError> {
        let aq = &a.q;
        let bq = &b.q;
        match op {
            "+" | "-" => {
                let minus = op == "-";
                if aq.kind == NumericKind::Percent || bq.kind == NumericKind::Percent {
                    if aq.kind == NumericKind::Percent || bq.kind != NumericKind::Percent {
                        let v = if minus { aq.v - bq.v } else { aq.v + bq.v };
                        if !v.is_finite() {
                            return Err(TokenError::IncompatibleUnits);
                        }
                        return Ok(PercentExpr {
                            q: Qty::new(v, aq.unit.clone(), NumericKind::Percent, None),
                            pure_percent: true,
                        });
                    }
                    let v = if minus {
                        aq.v - aq.v * bq.v
                    } else {
                        aq.v + aq.v * bq.v
                    };
                    if !v.is_finite() {
                        return Err(TokenError::IncompatibleUnits);
                    }
                    return Ok(PercentExpr {
                        q: Qty::new(v, aq.unit.clone(), aq.kind, None),
                        pure_percent: false,
                    });
                }
                if aq.unit.is_none() && bq.unit.is_none() {
                    let v = if minus { aq.v - bq.v } else { aq.v + bq.v };
                    if !v.is_finite() {
                        return Err(TokenError::IncompatibleUnits);
                    }
                    return Ok(PercentExpr {
                        q: Qty::new(v, None, NumericKind::Plain, None),
                        pure_percent: false,
                    });
                }
                let (Some(ua), Some(ub)) = (aq.unit.as_deref(), bq.unit.as_deref()) else {
                    return Err(TokenError::IncompatibleUnits);
                };
                if !same_quantity_unit(Some(ua), Some(ub), self.units) {
                    return Err(TokenError::IncompatibleUnits);
                }
                let vb = if is_currency_code(ua) && is_currency_code(ub) {
                    convert_currency_value(bq.v, ub, ua, self.rates)
                        .ok_or(TokenError::RatesUnavailable)?
                } else {
                    convert_quantity_unit(bq.v, ub, ua, self.units)
                        .ok_or(TokenError::IncompatibleUnits)?
                };
                let v = if minus { aq.v - vb } else { aq.v + vb };
                if !v.is_finite() {
                    return Err(TokenError::IncompatibleUnits);
                }
                Ok(PercentExpr {
                    q: Qty::new(
                        v,
                        Some(ua.to_owned()),
                        kept_kind(Some(ua), &[aq.kind, bq.kind]),
                        None,
                    ),
                    pure_percent: false,
                })
            }
            "*" => {
                if aq.unit.is_none() && bq.unit.is_none() {
                    let v = aq.v * bq.v;
                    if !v.is_finite() {
                        return Err(TokenError::IncompatibleUnits);
                    }
                    return Ok(PercentExpr {
                        q: Qty::new(v, None, NumericKind::Plain, None),
                        pure_percent: false,
                    });
                }
                if let Some(ua) = aq.unit.as_deref() {
                    if bq.unit.is_none() {
                        let v = aq.v * bq.v;
                        if !v.is_finite() {
                            return Err(TokenError::IncompatibleUnits);
                        }
                        return Ok(PercentExpr {
                            q: Qty::new(
                                v,
                                Some(ua.to_owned()),
                                kept_kind(Some(ua), &[aq.kind, bq.kind]),
                                None,
                            ),
                            pure_percent: false,
                        });
                    }
                }
                if aq.unit.is_none() {
                    if let Some(ub) = bq.unit.as_deref() {
                        let v = aq.v * bq.v;
                        if !v.is_finite() {
                            return Err(TokenError::IncompatibleUnits);
                        }
                        return Ok(PercentExpr {
                            q: Qty::new(
                                v,
                                Some(ub.to_owned()),
                                kept_kind(Some(ub), &[aq.kind, bq.kind]),
                                None,
                            ),
                            pure_percent: false,
                        });
                    }
                }
                Err(TokenError::IncompatibleUnits)
            }
            "/" => {
                if aq.unit.is_none() && bq.unit.is_none() {
                    if bq.v == 0.0 {
                        return Err(TokenError::DivisionByZero);
                    }
                    let v = aq.v / bq.v;
                    if !v.is_finite() {
                        return Err(TokenError::IncompatibleUnits);
                    }
                    return Ok(PercentExpr {
                        q: Qty::new(v, None, NumericKind::Plain, None),
                        pure_percent: false,
                    });
                }
                if let Some(ua) = aq.unit.as_deref() {
                    if bq.unit.is_none() {
                        if bq.v == 0.0 {
                            return Err(TokenError::DivisionByZero);
                        }
                        let v = aq.v / bq.v;
                        if !v.is_finite() {
                            return Err(TokenError::IncompatibleUnits);
                        }
                        return Ok(PercentExpr {
                            q: Qty::new(
                                v,
                                Some(ua.to_owned()),
                                kept_kind(Some(ua), &[aq.kind, bq.kind]),
                                None,
                            ),
                            pure_percent: false,
                        });
                    }
                }
                if aq.unit.is_none() && bq.unit.is_some() {
                    return Err(TokenError::IncompatibleUnits);
                }
                if let (Some(ua), Some(ub)) = (aq.unit.as_deref(), bq.unit.as_deref()) {
                    if same_quantity_unit(Some(ua), Some(ub), self.units) {
                        let bb = convert_quantity_unit(bq.v, ub, ua, self.units)
                            .ok_or(TokenError::IncompatibleUnits)?;
                        if bb == 0.0 {
                            return Err(TokenError::DivisionByZero);
                        }
                        let v = aq.v / bb;
                        if !v.is_finite() {
                            return Err(TokenError::IncompatibleUnits);
                        }
                        return Ok(PercentExpr {
                            q: Qty::new(v, None, NumericKind::Plain, None),
                            pure_percent: false,
                        });
                    }
                }
                Err(TokenError::IncompatibleUnits)
            }
            _ => Err(TokenError::Invalid),
        }
    }
}

/// Evaluates one line containing reference placeholders as quantities.
fn eval_token_expr(
    line: &str,
    quantities: &HashMap<String, Qty>,
    vars: &HashMap<String, f64>,
    format: &NumberFormat,
    rates: &Rates,
    units: &UnitContext,
) -> Result<Qty, TokenError> {
    TokenParser::evaluate(line, quantities, vars, format, rates, units)
}

// MARK: - Token binding and shared evaluation helpers

fn replace_markers(line: &str, byte_positions: &[usize], replacements: &[String]) -> String {
    let mut out = String::with_capacity(line.len() + 32);
    let mut last = 0;
    for (pos, replacement) in byte_positions.iter().zip(replacements) {
        out.push_str(&line[last..*pos]);
        out.push_str(replacement);
        last = pos + REFERENCE.len_utf8();
    }
    out.push_str(&line[last..]);
    out
}

fn token_names(line: &str, names: &Names, count: usize) -> Vec<String> {
    (0..count)
        .map(|k| {
            let mut candidate = format!("nxlreftok{k}");
            let lower = line.to_lowercase();
            while names.contains(&candidate) || lower.contains(&candidate) {
                candidate.push('x');
            }
            candidate
        })
        .collect()
}

fn names_with_tokens(
    names: &Names,
    token_names: &[String],
    quantities: &[Option<Qty>],
    boolean_mode: bool,
) -> Names {
    let mut trial = names.clone();
    for (name, q) in token_names.iter().zip(quantities) {
        let Some(q) = q else { continue };
        let value = if boolean_mode {
            match (q.bool_value, q.unit.is_none()) {
                (Some(b), true) => Value::Bool(b),
                (None, true) if q.v.is_finite() => Value::Scalar {
                    value: q.v,
                    kind: NumericKind::Plain,
                    fraction: None,
                },
                _ => continue,
            }
        } else if let Some(b) = q.bool_value {
            Value::Bool(b)
        } else if let Some((value, radix)) = q.integer {
            Value::Integer { value, radix }
        } else if let Some(unit) = q.unit.as_deref().filter(|u| is_currency_code(u)) {
            Value::Money {
                value: q.v,
                code: unit.to_ascii_uppercase(),
            }
        } else {
            Value::Scalar {
                value: q.v,
                kind: q.kind,
                fraction: q.fraction,
            }
        };
        trial.set(name, value);
    }
    trial
}

fn vars_all(names: &Names) -> HashMap<String, f64> {
    let mut vars = HashMap::new();
    for entry in names.entries() {
        match &entry.value {
            Value::Scalar { value, .. } if value.is_finite() => {
                vars.insert(entry.name.clone(), *value);
            }
            Value::Money { value, .. } if value.is_finite() => {
                vars.insert(entry.name.clone(), *value);
            }
            _ => {}
        }
    }
    vars
}

fn exact_linked_i64(value: f64) -> Option<i64> {
    if !value.is_finite() || value.round() != value {
        return None;
    }
    const LOW: f64 = -9_223_372_036_854_775_808.0;
    const HIGH: f64 = 9_223_372_036_854_775_808.0;
    if (LOW..HIGH).contains(&value) {
        Some(value as i64)
    } else {
        None
    }
}

fn token_integer_names(
    names: &Names,
    token_names: &[String],
    quantities: &[Option<Qty>],
) -> Option<Names> {
    let mut trial = names.clone();
    for (name, q) in token_names.iter().zip(quantities) {
        let q = q.as_ref()?;
        if q.bool_value.is_some() || q.unit.is_some() {
            return None;
        }
        if let Some((value, radix)) = q.integer {
            trial.set(name, Value::Integer { value, radix });
            continue;
        }
        if q.kind != NumericKind::Plain || q.fraction.is_some() {
            return None;
        }
        let value = exact_linked_i64(q.v)?;
        trial.set(name, Value::Integer { value, radix: 10 });
    }
    Some(trial)
}

fn starts_math(text: &str, names: &Names) -> bool {
    let trimmed = trim(text);
    let Some(c) = trimmed.chars().next() else {
        return false;
    };
    if c == REFERENCE || crate::text::is_number(c) || "+-*/^%<>=!".contains(c) || c == '(' {
        return true;
    }
    if c.is_alphabetic() || c == '_' {
        let word: String = trimmed
            .chars()
            .take_while(|c| c.is_alphabetic() || c.is_numeric() || *c == '_')
            .collect();
        let lower = word.to_lowercase();
        return matches!(
            lower.as_str(),
            "int" | "bin" | "oct" | "hex" | "true" | "false" | "if"
        ) || names.contains(&word);
    }
    false
}

fn is_word16(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Swift's weak exact-integer trigger: a standalone `and`/`or` with math
/// operands on both sides, or a declared integer name on the line.
fn has_weak_trigger(line: &str, names: &Names) -> bool {
    let bytes = line.as_bytes();
    for word in ["and", "or"] {
        let len = word.len();
        if bytes.len() >= len {
            for i in 0..=bytes.len() - len {
                if !bytes[i..i + len].eq_ignore_ascii_case(word.as_bytes()) {
                    continue;
                }
                if i > 0 && is_word16(bytes[i - 1]) {
                    continue;
                }
                if i + len < bytes.len() && is_word16(bytes[i + len]) {
                    continue;
                }
                let before = &line[..i];
                let after = &line[i + len..];
                if starts_math(before, names) && starts_math(after, names) {
                    return true;
                }
            }
        }
    }
    names
        .entries()
        .iter()
        .any(|e| matches!(e.value, Value::Integer { .. }) && line.contains(&e.name))
}

#[allow(clippy::too_many_arguments)]
fn weak_integer_token_pass(
    work: &str,
    bound_line: &str,
    names: &Names,
    trial: Option<&Names>,
    marker_count: usize,
    context: &Context,
) -> Option<Answer> {
    if !has_weak_trigger(work, names) {
        return None;
    }
    let trial = trial?;
    if marker_count > 1 || integer::base_phrase(bound_line).is_some() {
        return None;
    }
    integer::evaluate(bound_line, trial, context.format)
}

/// The strict unitless named/token expression core.
fn strict_expr_core(
    line: &str,
    names: &Names,
    extra_vars: &HashMap<String, Scalar>,
    context: &Context,
    format: &NumberFormat,
) -> Option<f64> {
    let found = names.find(line);
    let mut expr = line.to_owned();
    let mut vars: Variables = HashMap::new();
    let mut codes: HashSet<String> = HashSet::new();
    for entry in names.entries() {
        match &entry.value {
            Value::Scalar { value, .. } if value.is_finite() => {
                vars.insert(entry.name.clone(), Scalar::plain(*value));
            }
            Value::Money { value, .. } if value.is_finite() => {
                vars.insert(entry.name.clone(), Scalar::plain(*value));
            }
            _ => {}
        }
    }
    vars.extend(extra_vars.clone());
    for (index, m) in found.iter().enumerate() {
        let placeholder = names::placeholder(index);
        match &m.entry.value {
            Value::Scalar { value, .. } if value.is_finite() => {
                vars.insert(placeholder, Scalar::plain(*value));
            }
            Value::Money { value, code } if value.is_finite() => {
                vars.insert(placeholder, Scalar::plain(*value));
                codes.insert(code.to_ascii_uppercase());
            }
            _ => {}
        }
    }
    if codes.len() > 1 {
        return None;
    }
    if functions::has_call_head(line) && !codes.is_empty() {
        return None;
    }
    for (index, m) in found.iter().enumerate().rev() {
        expr.replace_range(m.range.clone(), &names::placeholder(index));
    }
    let trimmed = trim(&expr);
    if trimmed.is_empty() {
        return None;
    }
    let normalized = normalize(trimmed, format);
    let tokens = crate::tokenizer::tokenize(&normalized, format).ok()?;
    for token in &tokens {
        if let crate::tokenizer::Token::Identifier(word) = token {
            if word != "of" && !vars.contains_key(word) && !functions::is_known(word) {
                return None;
            }
        }
    }
    let (value, _) = parser::evaluate(&normalized, &vars, format, context.random).ok()?;
    (value.is_finite() && codes.is_empty()).then_some(value)
}

fn typed_bool_result(line: &str, variables: &Variables, format: &NumberFormat) -> Option<Answer> {
    let normalized = normalize(line, format);
    match parser::evaluate_typed(&normalized, variables, format, None).ok()? {
        Scalar::Number(value, kind) if value.is_finite() => Some(Answer::Number {
            value: round_result(value),
            unit: None,
            kind,
            fraction: None,
        }),
        Scalar::Bool(value) => Some(Answer::Boolean(value)),
        _ => None,
    }
}

fn money_context(line: &str, quantities: &[Option<Qty>]) -> bool {
    if !currency::marker_ranges(line).is_empty() {
        return true;
    }
    let units: Vec<&str> = quantities
        .iter()
        .filter_map(|q| q.as_ref())
        .filter_map(|q| q.unit.as_deref())
        .collect();
    let has_currency = units.iter().any(|u| is_currency_code(u));
    has_currency && units.iter().all(|u| is_currency_code(u))
}

/// Range-preserving neutral-prose mask; `None` when a non-neutral word is
/// not a declared single-word variable or `of`.
fn strip_token_prose(line: &str, vars: &HashMap<String, f64>) -> Option<String> {
    let annotations: Vec<std::ops::Range<usize>> = currency::mentions(line)
        .into_iter()
        .map(|m| m.range)
        .collect();
    let mut bytes = line.as_bytes().to_vec();
    for range in text::words_apart_from_digits(line) {
        if annotations
            .iter()
            .any(|a| range.start >= a.start && range.end <= a.end)
        {
            continue;
        }
        let word = &line[range.clone()];
        let lower = word.to_lowercase();
        if crate::money::is_neutral(&lower) {
            for b in &mut bytes[range.clone()] {
                *b = b' ';
            }
        } else if lower == "of" || vars.contains_key(word) {
            continue;
        } else {
            return None;
        }
    }
    Some(String::from_utf8(bytes).unwrap_or_default())
}

fn linked_date_arithmetic(
    line: &str,
    markers: &[(usize, usize)],
    quantities: &[Option<Qty>],
    today: crate::dates::Date,
) -> Option<LineResult> {
    if markers.is_empty() || markers.len() != quantities.len() {
        return None;
    }
    let zeros = vec!["0".to_owned(); markers.len()];
    let probe = replace_markers(
        line,
        &markers.iter().map(|(b, _)| *b).collect::<Vec<_>>(),
        &zeros,
    );
    let _ = dates::evaluate(&probe, today)?;
    let mut integers = Vec::with_capacity(markers.len());
    for (k, (byte, _)) in markers.iter().enumerate() {
        // The marker must be its own whitespace-delimited token and the next
        // word must be a duration word.
        if *byte > 0 {
            let before = char_before(line, *byte);
            if !matches!(before, Some(' ' | '\t')) {
                return Some(LineResult::error("Invalid expression"));
            }
        }
        let after = &line[byte + REFERENCE.len_utf8()..];
        let first = after
            .split([' ', '\t'])
            .find(|w| !w.is_empty())
            .unwrap_or("");
        if dates_duration_word(first).is_none() {
            return Some(LineResult::error("Invalid expression"));
        }
        let Some(q) = quantities[k].as_ref() else {
            return Some(LineResult::error("Invalid expression"));
        };
        if q.bool_value.is_some()
            || q.unit.is_some()
            || q.kind != NumericKind::Plain
            || q.fraction.is_some()
            || !q.v.is_finite()
        {
            return Some(LineResult::error("Invalid expression"));
        }
        let Some(integer) = exact_linked_i64(q.v) else {
            return Some(LineResult::error("Invalid expression"));
        };
        integers.push(integer.to_string());
    }
    let candidate = replace_markers(
        line,
        &markers.iter().map(|(b, _)| *b).collect::<Vec<_>>(),
        &integers,
    );
    match dates::evaluate(&candidate, today) {
        Some(Ok(answer)) => Some(LineResult::Answer(Answer::Date {
            date: answer.date,
            show_year: answer.show_year,
        })),
        _ => Some(LineResult::error("Invalid expression")),
    }
}

fn dates_duration_word(word: &str) -> Option<()> {
    matches!(
        word.to_lowercase().as_str(),
        "day" | "days" | "week" | "weeks" | "month" | "months" | "year" | "years"
    )
    .then_some(())
}

/// The typed variable table used by the strict boolean token route.
fn boolean_vars(names: &Names, token_names: &[String], quantities: &[Option<Qty>]) -> Variables {
    let mut vars: Variables = HashMap::new();
    for entry in names.entries() {
        match &entry.value {
            Value::Scalar { value, .. } if value.is_finite() => {
                vars.insert(entry.name.clone(), Scalar::plain(*value));
            }
            Value::Bool(b) => {
                vars.insert(entry.name.clone(), Scalar::Bool(*b));
            }
            _ => {}
        }
    }
    for (name, q) in token_names.iter().zip(quantities) {
        let Some(q) = q else { continue };
        if let Some(b) = q.bool_value {
            vars.insert(name.clone(), Scalar::Bool(b));
        } else if q.unit.is_none() && q.v.is_finite() {
            vars.insert(name.clone(), Scalar::plain(q.v));
        }
    }
    vars
}

fn token_source_state(
    result: &LineResult,
    format: &NumberFormat,
    decimal_places: usize,
) -> Option<(TokenState, Option<Qty>)> {
    let answer = match result {
        LineResult::Answer(answer) => answer,
        _ => return None,
    };
    match answer {
        Answer::Number {
            value,
            unit,
            kind,
            fraction,
        } if value.is_finite() => {
            let value = *value;
            let state = if *kind != NumericKind::Plain {
                TokenState::ActiveKinded {
                    value,
                    unit: unit.clone(),
                    kind: *kind,
                    fraction: *fraction,
                    display: format_kinded(
                        value,
                        unit.as_deref(),
                        *kind,
                        *fraction,
                        decimal_places,
                        format,
                    ),
                }
            } else {
                TokenState::Active {
                    value,
                    unit: unit.clone(),
                    display: format_quantity_ctx(value, unit.as_deref(), decimal_places, format),
                }
            };
            Some((
                state,
                Some(Qty {
                    v: value,
                    unit: unit.clone(),
                    kind: *kind,
                    fraction: *fraction,
                    bool_value: None,
                    integer: None,
                }),
            ))
        }
        Answer::Money { value, code } if value.is_finite() => {
            let state = TokenState::Active {
                value: *value,
                unit: Some(code.clone()),
                display: format_money_ctx(*value, code, format),
            };
            Some((
                state,
                Some(Qty::new(*value, Some(code.clone()), NumericKind::Plain, None)),
            ))
        }
        Answer::Variable {
            name,
            value,
            kind,
            fraction,
        } if value.is_finite() => {
            let value = *value;
            let display = if *kind != NumericKind::Plain || fraction.is_some() {
                format_kinded(value, None, *kind, *fraction, decimal_places, format)
            } else {
                format::display_value(value, decimal_places, format)
            };
            let state = if *kind != NumericKind::Plain {
                TokenState::ActiveKinded {
                    value,
                    unit: None,
                    kind: *kind,
                    fraction: *fraction,
                    display,
                }
            } else {
                TokenState::Active {
                    value,
                    unit: None,
                    display,
                }
            };
            Some((state, Some(Qty::new(value, None, *kind, *fraction))))
        }
        Answer::Boolean(value) => Some((
            TokenState::ActiveBool {
                value: *value,
                display: if *value {
                    "true".to_owned()
                } else {
                    "false".to_owned()
                },
            },
            Some(Qty {
                v: 0.0,
                unit: None,
                kind: NumericKind::Plain,
                fraction: None,
                bool_value: Some(*value),
                integer: None,
            }),
        )),
        Answer::Integer { value, radix } => Some((
            TokenState::ActiveInteger {
                value: *value,
                radix: *radix,
                display: format_integer_display(*value, *radix, format),
            },
            Some(Qty {
                v: *value as f64,
                unit: None,
                kind: NumericKind::Plain,
                fraction: None,
                bool_value: None,
                integer: Some((*value, *radix)),
            }),
        )),
        Answer::IntegerVariable { value, radix, .. } => Some((
            TokenState::ActiveInteger {
                value: *value,
                radix: *radix,
                display: format_integer_display(*value, *radix, format),
            },
            Some(Qty {
                v: *value as f64,
                unit: None,
                kind: NumericKind::Plain,
                fraction: None,
                bool_value: None,
                integer: Some((*value, *radix)),
            }),
        )),
        Answer::Location { name, country, coordinate } => Some((
            TokenState::ActiveCoordinate {
                coordinate: *coordinate,
                place_name: name.clone(),
                country: country.clone(),
                display: GeoPresentation::coordinate_text(*coordinate, format),
            },
            None,
        )),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_token_line(
    work: &str,
    line_index: usize,
    doc_start: usize,
    names: &mut Names,
    context: &Context,
    memo: &[Option<LineResult>],
    id_to_index: &HashMap<String, usize>,
    ref_at: &HashMap<usize, AnswerReference>,
    dynamic_indices: &HashSet<usize>,
    token_states: &mut BTreeMap<usize, TokenState>,
) -> LineResult {
    let format = context.format;
    let decimal_places = context.decimal_places;

    if let Some((lhs, _)) = logic::assignment(work) {
        let lhs_trimmed = trim(lhs);
        if names.is_constant(lhs_trimmed) {
            return LineResult::error("Cannot assign to constant");
        }
    }

    let marker_chars: Vec<(usize, usize)> = {
        let mut found = Vec::new();
        let mut utf16 = 0;
        for (byte, c) in work.char_indices() {
            if c == REFERENCE {
                found.push((byte, utf16));
            }
            utf16 += c.len_utf16();
        }
        found
    };
    let byte_positions: Vec<usize> = marker_chars.iter().map(|(b, _)| *b).collect();

    let mut refs_here: Vec<Option<AnswerReference>> = Vec::with_capacity(marker_chars.len());
    let mut quantities: Vec<Option<Qty>> = Vec::with_capacity(marker_chars.len());
    let mut any_broken = false;
    for (_, line_utf16) in &marker_chars {
        let doc_pos = doc_start + line_utf16;
        let reference = ref_at.get(&doc_pos).cloned();
        let label = reference.as_ref().map_or(1, |r| r.label_line);
        refs_here.push(reference.clone());
        let resolved = reference.as_ref().and_then(|r| {
            let src_idx = *id_to_index.get(&r.source_line_id)?;
            if src_idx >= line_index || dynamic_indices.contains(&src_idx) {
                return None;
            }
            let src = memo.get(src_idx)?.as_ref()?;
            token_source_state(src, format, decimal_places)
        });
        match resolved {
            Some((state, qty)) => {
                token_states.insert(doc_pos, state);
                quantities.push(qty);
            }
            None => {
                token_states.insert(doc_pos, TokenState::Broken { line: label });
                quantities.push(None);
                any_broken = true;
            }
        }
    }

    let is_bare = marker_chars.len() == 1
        && trim(&replace_markers(work, &byte_positions, &[String::new()])).is_empty();
    if is_bare {
        if any_broken {
            return LineResult::BrokenToken {
                line: refs_here[0].as_ref().map_or(1, |r| r.label_line),
            };
        }
        let doc_pos = doc_start + marker_chars[0].1;
        if let Some(TokenState::ActiveInteger { value, radix, .. }) = token_states.get(&doc_pos) {
            return LineResult::Answer(Answer::Integer {
                value: *value,
                radix: *radix,
            });
        }
        if let Some(TokenState::ActiveCoordinate {
            coordinate,
            place_name,
            country,
            ..
        }) = token_states.get(&doc_pos)
        {
            return LineResult::Answer(Answer::Location {
                name: place_name.clone(),
                country: country.clone(),
                coordinate: *coordinate,
            });
        }
        if let Some(q) = quantities[0].as_ref() {
            if let Some(b) = q.bool_value {
                return LineResult::Answer(Answer::Boolean(b));
            }
            if q.kind != NumericKind::Plain || q.fraction.is_some() {
                return LineResult::Answer(Answer::Number {
                    value: round_result(q.v),
                    unit: q.unit.clone(),
                    kind: q.kind,
                    fraction: q.fraction,
                });
            }
            return LineResult::Answer(Answer::Number {
                value: round_result(q.v),
                unit: q.unit.clone(),
                kind: NumericKind::Plain,
                fraction: None,
            });
        }
    }
    if any_broken {
        return LineResult::error("Invalid reference");
    }

    if let Some(result) = r85_token_geo_distance(
        work,
        &marker_chars,
        doc_start,
        token_states,
        context,
        decimal_places,
    ) {
        return result;
    }

    // Calendar arithmetic with linked integer magnitudes.
    if let Some(result) = linked_date_arithmetic(work, &marker_chars, &quantities, context.today) {
        return result;
    }

    let generated_names = token_names(work, names, marker_chars.len());
    let bound_line = replace_markers(work, &byte_positions, &generated_names);

    let qmap: HashMap<String, Qty> = generated_names
        .iter()
        .zip(quantities.iter())
        .filter_map(|(name, q)| q.clone().map(|q| (name.clone(), q)))
        .collect();

    // The everyday arithmetic phrases around live quantities.
    let phrase_ready = quantities.iter().all(|q| {
        q.as_ref().is_some_and(|q| {
            q.bool_value.is_none()
                && (q.unit.is_none() || q.unit.as_deref().is_some_and(is_currency_code))
        })
    });
    if phrase_ready {
        let mut token_env = names.clone();
        let mut named_line = work.to_owned();
        let phrase_names: Vec<String> = (0..marker_chars.len())
            .map(|k| format!("phrasetoken{k}"))
            .collect();
        for (k, name) in phrase_names.iter().enumerate() {
            let q = quantities[k].as_ref().unwrap();
            let value = match q.unit.as_deref() {
                Some(code) if is_currency_code(code) => Value::Money {
                    value: q.v,
                    code: code.to_owned(),
                },
                _ => Value::Scalar {
                    value: q.v,
                    kind: q.kind,
                    fraction: q.fraction,
                },
            };
            token_env.set(name, value);
        }
        // Replace markers in reverse byte order with per-marker names.
        for (k, (byte, _)) in marker_chars.iter().enumerate().rev() {
            named_line.replace_range(*byte..*byte + REFERENCE.len_utf8(), &phrase_names[k]);
        }
        if let Some(answer) = crate::math_phrases::evaluate(&named_line, &mut token_env, context) {
            if let Some((lhs, _)) = logic::assignment(work) {
                let lhs = trim(lhs);
                if let Some(entry) = token_env.get(lhs) {
                    names.set(lhs, entry.value.clone());
                }
            }
            return LineResult::Answer(answer);
        }
    }

    // Package 2: financial phrases with token money operands
    // (`<token> after 3 years at 7%`, `<token> invested <token2>
    // returned`, `<token> in 1990 dollars`). The resolver maps a
    // marker-only operand to its resolved money quantity by exact
    // position; the lane itself owns the phrase grammar and formulas.
    if marker_chars.len() <= 2 {
        let leading_bytes = work
            .bytes()
            .take_while(|byte| *byte == b' ' || *byte == b'\t')
            .count();
        let leading_utf16 = sheet::utf16_len(&work[..leading_bytes]);
        let trimmed_line = trim(&work[leading_bytes..]);
        let token_positions: Vec<usize> = marker_chars.iter().map(|(_, utf)| *utf).collect();
        let token_resolver = |text: &str, offset: usize| -> crate::financial::MoneyResolution {
            let absolute = leading_utf16 + offset;
            if let Some(k) = token_positions.iter().position(|position| *position == absolute) {
                return match quantities.get(k).and_then(Option::as_ref) {
                    None => crate::financial::MoneyResolution::None,
                    Some(q) => match q.unit.as_deref() {
                        Some(unit) if is_currency_code(unit) => {
                            crate::financial::MoneyResolution::Money {
                                value: q.v,
                                code: unit.to_owned(),
                            }
                        }
                        _ => crate::financial::MoneyResolution::Malformed,
                    },
                };
            }
            crate::financial::environment_money(text, names, format, context.rates)
        };
        match crate::financial::try_line(trimmed_line, names, context, Some(&token_resolver)) {
            crate::financial::Outcome::Result(answer) => return LineResult::Answer(answer),
            crate::financial::Outcome::Error(message) => {
                return LineResult::Answer(Answer::Error(message.into()));
            }
            crate::financial::Outcome::NotMine => {}
        }
    }

    // Percentage phrases with quantities standing in named slots.
    if quantities.iter().all(Option::is_some) {
        let percent_names: Vec<String> = (0..marker_chars.len())
            .map(|k| format!("r83tok{k}"))
            .collect();
        let mut token_env = names.clone();
        for (k, name) in percent_names.iter().enumerate() {
            let q = quantities[k].as_ref().unwrap();
            let value = if q.bool_value.is_some() {
                Value::Scalar {
                    value: 0.0,
                    kind: NumericKind::Plain,
                    fraction: None,
                }
            } else if let Some(unit) = q.unit.as_deref().filter(|u| is_currency_code(u)) {
                Value::Money {
                    value: q.v,
                    code: unit.to_ascii_uppercase(),
                }
            } else {
                Value::Scalar {
                    value: q.v,
                    kind: q.kind,
                    fraction: q.fraction,
                }
            };
            token_env.set(name, value);
        }
        let percent_line = replace_markers(work, &byte_positions, &percent_names);
        match crate::percent::evaluate_forms(
            &percent_line,
            &token_env,
            context,
            context.rates,
            context.units,
        ) {
            crate::percent::PercentForms::NotMine => {}
            crate::percent::PercentForms::Dangling => {
                return LineResult::error("Invalid expression");
            }
            crate::percent::PercentForms::Malformed => {
                return LineResult::error("Invalid reference");
            }
            crate::percent::PercentForms::RatesUnavailable => {
                return LineResult::error("Rates unavailable");
            }
            crate::percent::PercentForms::Answered(answer) => match answer {
                Answer::Number {
                    value,
                    unit,
                    kind,
                    fraction,
                } if value.is_finite() => {
                    return LineResult::Answer(Answer::Number {
                        value: round_result(value),
                        unit,
                        kind,
                        fraction,
                    });
                }
                Answer::Number { .. } => return LineResult::error("Invalid expression"),
                Answer::Money { value, code } => {
                    return LineResult::Answer(Answer::Money {
                        value: round_result(value),
                        code,
                    });
                }
                _ => {}
            },
        }
    }

    // A single leading linked value in an ordinary conversion line.
    if marker_chars.len() == 1 {
        if let Some(q) = quantities[0].as_ref() {
            if q.bool_value.is_none()
                && q.v.is_finite()
                && (q.unit.is_some() || q.kind == NumericKind::Plain)
                && trim(&work[..marker_chars[0].0]).is_empty()
            {
                let suffix = &work[marker_chars[0].0 + REFERENCE.len_utf8()..];
                if let Some(answer) = crate::convert::evaluate_linked(
                    suffix,
                    q.v,
                    q.unit.as_deref(),
                    context.rates,
                    format,
                    context.units,
                ) {
                    return LineResult::Answer(answer);
                }
            }
        }
    }

    // Assignment: `name = <token expression>`.
    if let Some((lhs_raw, rhs_raw)) = logic::assignment(work) {
        if !lhs_raw.contains(REFERENCE) {
            let lhs = trim(lhs_raw);
            if names::is_identifier(lhs) {
                if names.is_constant(lhs) {
                    return LineResult::error("Cannot assign to constant");
                }
                let rhs_start = work.len() - rhs_raw.len();
                let rhs_markers: Vec<(usize, usize)> = marker_chars
                    .iter()
                    .filter(|(byte, _)| *byte >= rhs_start)
                    .map(|(byte, utf)| (*byte - rhs_start, *utf))
                    .collect();
                let rhs_names = token_names(rhs_raw, names, rhs_markers.len());
                let rhs_quantities: Vec<Qty> = quantities.clone().into_iter().flatten().collect();
                let rhs_qmap: HashMap<String, Qty> = rhs_names
                    .iter()
                    .zip(rhs_quantities.iter())
                    .map(|(n, q)| (n.clone(), q.clone()))
                    .collect();
                let rhs_bound = replace_markers(
                    rhs_raw,
                    &rhs_markers.iter().map(|(b, _)| *b).collect::<Vec<_>>(),
                    &rhs_names,
                );
                let rhs_all_unitless =
                    !rhs_quantities.is_empty() && rhs_quantities.iter().all(|q| q.unit.is_none());
                let rhs_has_bool = rhs_quantities.iter().any(|q| q.bool_value.is_some());
                let bool_trial = names_with_tokens(
                    names,
                    &rhs_names,
                    &rhs_quantities.iter().cloned().map(Some).collect::<Vec<_>>(),
                    true,
                );
                if rhs_has_bool || logic::is_likely_boolean(&rhs_bound, &bool_trial) {
                    let bool_vars = boolean_vars(
                        names,
                        &rhs_names,
                        &rhs_quantities.iter().cloned().map(Some).collect::<Vec<_>>(),
                    );
                    if let Some(result) = typed_bool_result(&rhs_bound, &bool_vars, format) {
                        match result {
                            Answer::Boolean(b) => {
                                names.set(lhs, Value::Bool(b));
                                return LineResult::Answer(Answer::Boolean(b));
                            }
                            Answer::Number { value, .. } => {
                                names.set(
                                    lhs,
                                    Value::Scalar {
                                        value,
                                        kind: NumericKind::Plain,
                                        fraction: None,
                                    },
                                );
                                return LineResult::Answer(Answer::Variable {
                                    name: lhs.to_owned(),
                                    value,
                                    kind: NumericKind::Plain,
                                    fraction: None,
                                });
                            }
                            _ => {}
                        }
                    }
                    return LineResult::error("Invalid expression");
                }
                if rhs_all_unitless && (functions::has_call_head(rhs_raw) || rhs_raw.contains('^'))
                {
                    // Swift replaces token markers with the same
                    // `namePlaceholder(k)` namespace that `strictExprCore`
                    // uses for declared names, so a token and the k-th
                    // named value share one variable when both occur.
                    let placeholder_names: Vec<String> =
                        (0..rhs_markers.len()).map(names::placeholder).collect();
                    let rhs_strict_line = replace_markers(
                        rhs_raw,
                        &rhs_markers.iter().map(|(b, _)| *b).collect::<Vec<_>>(),
                        &placeholder_names,
                    );
                    let mut extra: HashMap<String, Scalar> = HashMap::new();
                    for (k, q) in rhs_quantities.iter().enumerate() {
                        if q.v.is_finite() {
                            extra.insert(names::placeholder(k), Scalar::plain(q.v));
                        }
                    }
                    if let Some(value) = strict_expr_core(
                        &rhs_strict_line,
                        names,
                        &extra,
                        context,
                        &NumberFormat::legacy(),
                    ) {
                        names.set(
                            lhs,
                            Value::Scalar {
                                value,
                                kind: NumericKind::Plain,
                                fraction: None,
                            },
                        );
                        return LineResult::Answer(Answer::Variable {
                            name: lhs.to_owned(),
                            value: round_result(value),
                            kind: NumericKind::Plain,
                            fraction: None,
                        });
                    }
                    return LineResult::error("Invalid expression");
                }
                let vars = vars_all(names);
                return match eval_token_expr(
                    &rhs_bound,
                    &rhs_qmap,
                    &vars,
                    format,
                    context.rates,
                    context.units,
                ) {
                    Ok(q) => {
                        if let Some(unit) = q.unit.as_deref().filter(|u| is_currency_code(u)) {
                            let code = unit.to_ascii_uppercase();
                            names.set(
                                lhs,
                                Value::Money {
                                    value: q.v,
                                    code: code.clone(),
                                },
                            );
                            LineResult::Answer(Answer::Money {
                                value: round_result(q.v),
                                code,
                            })
                        } else if q.unit.is_some() {
                            LineResult::error("Units cannot be assigned")
                        } else {
                            names.set(
                                lhs,
                                Value::Scalar {
                                    value: q.v,
                                    kind: NumericKind::Plain,
                                    fraction: None,
                                },
                            );
                            LineResult::Answer(Answer::Variable {
                                name: lhs.to_owned(),
                                value: round_result(q.v),
                                kind: NumericKind::Plain,
                                fraction: None,
                            })
                        }
                    }
                    Err(TokenError::RatesUnavailable) => LineResult::error("Rates unavailable"),
                    Err(_) => LineResult::error("Invalid expression"),
                };
            }
            return LineResult::error("Invalid assignment");
        }
    }

    let all_unitless = quantities
        .iter()
        .all(|q| q.as_ref().is_some_and(|q| q.unit.is_none()));

    let integer_trial = token_integer_names(names, &generated_names, &quantities);
    let strong_trigger = integer::is_integer_syntax(work, names);
    if strong_trigger {
        if let Some(trial) = integer_trial.as_ref() {
            // Swift 5.0.1 replaces markers forward at their original
            // offsets, so more than one marker corrupts the evaluation
            // copy, and it never strips a base phrase before the exact
            // engine. Both cases surface the generic error there.
            if marker_chars.len() > 1 || integer::base_phrase(&bound_line).is_some() {
                return LineResult::error("Invalid expression");
            }
            if let Some(answer) = integer::evaluate(&bound_line, trial, format) {
                return LineResult::Answer(answer);
            }
        }
    }

    let has_bool_token = quantities
        .iter()
        .any(|q| q.as_ref().is_some_and(|q| q.bool_value.is_some()));
    let bool_trial = names_with_tokens(names, &generated_names, &quantities, true);
    if has_bool_token || logic::is_likely_boolean(&bound_line, &bool_trial) {
        let bool_vars = boolean_vars(names, &generated_names, &quantities);
        if let Some(answer) = typed_bool_result(&bound_line, &bool_vars, format) {
            return LineResult::Answer(answer);
        }
        if !strong_trigger {
            if let Some(answer) = weak_integer_token_pass(
                work,
                &bound_line,
                names,
                integer_trial.as_ref(),
                marker_chars.len(),
                context,
            ) {
                return LineResult::Answer(answer);
            }
        }
        return LineResult::error("Invalid expression");
    }

    if all_unitless
        && currency::marker_ranges(work).is_empty()
        && (functions::has_call_head(work) || work.contains('^'))
    {
        let placeholder_names: Vec<String> =
            (0..marker_chars.len()).map(names::placeholder).collect();
        let strict_line = replace_markers(work, &byte_positions, &placeholder_names);
        let mut extra: HashMap<String, Scalar> = HashMap::new();
        for (k, q) in quantities.iter().enumerate() {
            if let Some(q) = q {
                if q.v.is_finite() {
                    extra.insert(names::placeholder(k), Scalar::plain(q.v));
                }
            }
        }
        if let Some(value) = strict_expr_core(
            &strict_line,
            names,
            &extra,
            context,
            &NumberFormat::legacy(),
        ) {
            return LineResult::Answer(Answer::Number {
                value: round_result(value),
                unit: None,
                kind: NumericKind::Plain,
                fraction: None,
            });
        }
        return LineResult::error("Invalid expression");
    }

    let money_ctx = money_context(work, &quantities);
    let expr_source = if money_ctx {
        let vars = vars_all(names);
        match strip_token_prose(work, &vars) {
            Some(stripped) => stripped,
            None => return LineResult::error("Invalid expression"),
        }
    } else {
        work.to_owned()
    };
    let expr_bound = replace_markers(&expr_source, &byte_positions, &generated_names);
    let vars = vars_all(names);
    match eval_token_expr(
        &expr_bound,
        &qmap,
        &vars,
        format,
        context.rates,
        context.units,
    ) {
        Ok(q) => {
            if q.kind != NumericKind::Plain || q.fraction.is_some() {
                LineResult::Answer(Answer::Number {
                    value: round_result(q.v),
                    unit: q.unit,
                    kind: q.kind,
                    fraction: q.fraction,
                })
            } else {
                LineResult::Answer(Answer::Number {
                    value: round_result(q.v),
                    unit: q.unit,
                    kind: NumericKind::Plain,
                    fraction: None,
                })
            }
        }
        Err(TokenError::RatesUnavailable) => LineResult::error("Rates unavailable"),
        Err(_) => {
            if !strong_trigger {
                if let Some(answer) = weak_integer_token_pass(
                    work,
                    &bound_line,
                    names,
                    integer_trial.as_ref(),
                    marker_chars.len(),
                    context,
                ) {
                    return LineResult::Answer(answer);
                }
            }
            LineResult::error("Invalid expression")
        }
    }
}

/// r85: `distance between <endpoint> and <endpoint>` where each endpoint is
/// a coordinate token, a plain place resolved through the shared geo context,
/// or an explicit coordinate pair. A broken/non-coordinate token or an
/// unresolvable place is a visible error; a loading place stays quiet.
#[allow(clippy::too_many_arguments)]
fn r85_token_geo_distance(
    work: &str,
    marker_chars: &[(usize, usize)],
    doc_start: usize,
    token_states: &BTreeMap<usize, TokenState>,
    context: &Context,
    _decimal_places: usize,
) -> Option<LineResult> {
    if marker_chars.is_empty() {
        return None;
    }
    let trimmed = trim(work);
    if trimmed.len() < 16
        || !trimmed.is_char_boundary(16)
        || !trimmed[..16].eq_ignore_ascii_case("distance between")
    {
        return None;
    }
    let line_start = work.find(trimmed).unwrap_or(0);
    let rest = &trimmed[16..];
    let bytes = rest.as_bytes();
    let mut last = None;
    if bytes.len() >= 5 {
        for i in 0..=bytes.len() - 5 {
            if rest.is_char_boundary(i) && bytes[i..i + 5].eq_ignore_ascii_case(b" and ") {
                last = Some(i);
            }
        }
    }
    let last = last?;
    let raw_a = &rest[..last];
    let raw_b = &rest[last + 5..];
    let side_a = trim(raw_a);
    let side_b = trim(raw_b);
    if side_a.is_empty() || side_b.is_empty() {
        return None;
    }
    let rest_start = line_start + 16;
    let side_a_start = rest_start + raw_a.find(side_a).unwrap_or(0);
    let side_b_start = rest_start + last + 5 + raw_b.find(side_b).unwrap_or(0);

    enum Resolution {
        Known(GeoCoordinate),
        Loading,
        Failed,
    }
    let resolve_side = |side: &str, side_start: usize| -> Resolution {
        if side.contains(REFERENCE) {
            let count = side.matches(REFERENCE).count();
            let after_removal = side.replacen(REFERENCE, "", 1);
            if count != 1 || !trim(&after_removal).is_empty() {
                return Resolution::Failed;
            }
            let Some(relative) = side.find(REFERENCE) else {
                return Resolution::Failed;
            };
            let absolute = side_start + relative;
            let Some((_, utf16)) = marker_chars.iter().find(|(byte, _)| *byte == absolute) else {
                return Resolution::Failed;
            };
            let doc_pos = doc_start + utf16;
            return match token_states.get(&doc_pos) {
                Some(TokenState::ActiveCoordinate { coordinate, .. }) => {
                    Resolution::Known(*coordinate)
                }
                _ => Resolution::Failed,
            };
        }
        let Some(endpoint) = geo::parse_geo_endpoint(side, context.format) else {
            return Resolution::Failed;
        };
        match endpoint {
            GeoEndpoint::Coordinate(coordinate) => Resolution::Known(coordinate),
            GeoEndpoint::Place { key, .. } => {
                let geo = context.geo();
                if let Some(snapshot) = geo.snapshots.get(&key) {
                    if snapshot.is_valid() {
                        return Resolution::Known(snapshot.coordinate());
                    }
                }
                if geo.pending_keys.contains(&key) {
                    Resolution::Loading
                } else {
                    Resolution::Failed
                }
            }
        }
    };
    let ra = resolve_side(side_a, side_a_start);
    let rb = resolve_side(side_b, side_b_start);
    if matches!(ra, Resolution::Failed) || matches!(rb, Resolution::Failed) {
        return Some(LineResult::error(geo::UNAVAILABLE_MESSAGE));
    }
    let (Resolution::Known(ca), Resolution::Known(cb)) = (ra, rb) else {
        return Some(LineResult::Skip);
    };
    let distance = Haversine::meters(ca, cb);
    if distance >= 1000.0 {
        Some(LineResult::Answer(Answer::Number {
            value: round_result(distance / 1000.0),
            unit: Some("km".to_owned()),
            kind: NumericKind::Plain,
            fraction: None,
        }))
    } else {
        Some(LineResult::Answer(Answer::Number {
            value: round_result(distance),
            unit: Some("m".to_owned()),
            kind: NumericKind::Plain,
            fraction: None,
        }))
    }
}

/// A line without links. Unlike [`sheet::evaluate`], every line that starts
/// with `#` stays blank here, so `#2x` is no calculation.
fn plain_line(line: &str, names: &mut Names, context: &Context) -> LineResult {
    if trim(line).is_empty() || line.starts_with('#') {
        return LineResult::Blank;
    }
    if let Some(title) = line.strip_prefix("// ") {
        return LineResult::Title(trim(title).to_owned());
    }
    if line.starts_with("//") {
        return LineResult::Blank;
    }
    line::evaluate(line, names, context).map_or(LineResult::Skip, LineResult::Answer)
}

/// Resolves a whole sheet with live answer references. Returns one line per
/// logical source line (in order) and one state per marker in the content.
pub fn resolve(
    content: &str,
    line_ids: &[String],
    references: &[AnswerReference],
    names: &mut Names,
    context: &Context,
) -> ResolvedSheet {
    let lines: Vec<&str> = content.split('\n').collect();
    let mut doc_offsets: Vec<usize> = Vec::with_capacity(lines.len());
    let mut offset = 0;
    for line in &lines {
        doc_offsets.push(offset);
        offset += sheet::utf16_len(line) + 1;
    }
    let mut id_to_index: HashMap<String, usize> = HashMap::new();
    for (i, id) in line_ids.iter().enumerate() {
        id_to_index.entry(id.clone()).or_insert(i);
    }
    let mut ref_at: HashMap<usize, AnswerReference> = HashMap::new();
    for reference in references {
        ref_at.insert(reference.location, reference.clone());
    }

    let ephemeral = RandomContext::new(None, Rc::default());
    let random = context.random.unwrap_or(&ephemeral);
    let ctx = Context {
        random: Some(random),
        ..*context
    };

    let mut aggregate = SheetAggregateState::new();
    let mut tag_aggregates = TagAggregateState::new();
    let mut dynamic_names: HashSet<String> = HashSet::new();
    let mut dynamic_indices: HashSet<usize> = HashSet::new();
    let mut memo: Vec<Option<LineResult>> = vec![None; lines.len()];
    let mut token_states: BTreeMap<usize, TokenState> = BTreeMap::new();
    let mut out: Vec<SheetLine> = Vec::with_capacity(lines.len());

    for (index, line) in lines.iter().enumerate() {
        let analysis = SheetLineAnalysis::parse(line);
        let result: LineResult;
        let mut is_total = false;
        let mut metadata = SheetLineMetadata::Ordinary;
        let mut is_dynamic = false;
        let mut occupies_legacy_slot = true;
        let mut is_derived = false;

        match analysis.kind {
            SheetLineKind::Blank | SheetLineKind::Comment | SheetLineKind::TagOnly => {
                result = LineResult::Blank;
            }
            SheetLineKind::Heading => {
                result = LineResult::Blank;
                aggregate.boundary();
                occupies_legacy_slot = false;
            }
            SheetLineKind::CommentTitle => {
                result = LineResult::Title(trim(&line[2..]).to_owned());
            }
            SheetLineKind::Divider => {
                result = LineResult::Blank;
                metadata = SheetLineMetadata::Divider;
                aggregate.boundary();
                tag_aggregates.boundary();
                occupies_legacy_slot = false;
            }
            SheetLineKind::TotalCommand | SheetLineKind::Expression => {
                if !budget::accepts(line) {
                    result = LineResult::Skip;
                } else {
                    let work = analysis.evaluation_projection.as_str();
                    let key = line_ids
                        .get(index)
                        .cloned()
                        .unwrap_or_else(|| format!("{}", index + 1));
                    random.begin_line(&key);
                    if let Some(command) = parse_tag_aggregate(&analysis) {
                        let (answer, dynamic) = tag_aggregates.resolve(&command);
                        result = answer;
                        metadata = SheetLineMetadata::TagAggregate;
                        is_total = true;
                        is_dynamic = dynamic;
                        is_derived = true;
                    } else if work.contains(REFERENCE) {
                        let token_result = eval_token_line(
                            work,
                            index,
                            doc_offsets[index] + analysis.projection_offset,
                            names,
                            &ctx,
                            &memo,
                            &id_to_index,
                            &ref_at,
                            &dynamic_indices,
                            &mut token_states,
                        );
                        result = token_result;
                        let consumed = random.did_consume();
                        let referenced_dynamic = names
                            .find(work)
                            .iter()
                            .any(|m| dynamic_names.contains(&m.entry.name));
                        if consumed || referenced_dynamic {
                            is_dynamic = true;
                            metadata = SheetLineMetadata::Dynamic;
                            if let Some(lhs) = logic::assigned_name(work) {
                                dynamic_names.insert(lhs);
                            }
                        }
                        let eligible = SheetAggregateState::contribution(&result, work);
                        tag_aggregates.observe(&analysis.tags, eligible, is_dynamic);
                    } else if let Some(command) = parse_inline_total(work, names) {
                        let (answer, dynamic) = aggregate.resolve_legacy_total(command);
                        if matches!(answer, LineResult::Answer(Answer::Number { .. })) {
                            is_total = true;
                            metadata = SheetLineMetadata::LegacyTotal;
                        }
                        is_dynamic = dynamic;
                        result = answer;
                        occupies_legacy_slot = false;
                    } else if let Some(command) =
                        parse_aggregate_command(work, names, context.format)
                    {
                        let (answer, meta, dynamic) =
                            resolve_aggregate_command(&command, names, &mut aggregate);
                        if dynamic {
                            match &command {
                                crate::aggregate::SheetAggregateCommand::NamedSubtotal {
                                    name,
                                    ..
                                }
                                | crate::aggregate::SheetAggregateCommand::NamedGrandTotal(name) => {
                                    dynamic_names.insert(name.clone());
                                }
                                _ => {}
                            }
                        }
                        result = answer;
                        metadata = meta;
                        is_total = true;
                        is_dynamic = dynamic;
                        is_derived = true;
                    } else {
                        result = plain_line(work, names, &ctx);
                        let consumed = random.did_consume();
                        let referenced_dynamic = names
                            .find(work)
                            .iter()
                            .any(|m| dynamic_names.contains(&m.entry.name));
                        if consumed || referenced_dynamic {
                            is_dynamic = true;
                            metadata = SheetLineMetadata::Dynamic;
                            if let Some(lhs) = logic::assigned_name(work) {
                                dynamic_names.insert(lhs);
                            }
                        }
                        let eligible = SheetAggregateState::contribution(&result, work);
                        tag_aggregates.observe(&analysis.tags, eligible, is_dynamic);
                    }
                }
            }
        }

        if is_dynamic {
            dynamic_indices.insert(index);
        }
        if occupies_legacy_slot {
            aggregate.observe(
                &result,
                &analysis.evaluation_projection,
                is_derived,
                is_dynamic,
            );
        }
        memo[index] = Some(result.clone());
        out.push(SheetLine {
            source_line_index: index,
            result,
            is_total,
            metadata,
            is_dynamic,
        });
    }

    let tokens = token_states
        .into_iter()
        .map(|(location, state)| TokenResolution { location, state })
        .collect();
    ResolvedSheet { lines: out, tokens }
}
