//! One line of a sheet, from its text to its answer. Lanes are tried in a
//! fixed order; the first one that recognizes the line answers it.

use crate::answer::Answer;
use crate::convert;
use crate::dates::{self, Date};
use crate::duration;
use crate::financial::{self, FinancialContext};
use crate::format::round_result;
use crate::geo::{self, GeoContext};
use crate::functions;
use crate::integer;
use crate::logic::{self, assignment, is_assignment};
use crate::math_phrases;
use crate::mixed::{self, UnitSystem};
use crate::money::{self, Money};
use crate::names::{assignable, is_identifier, Names, Value};
use crate::normalize::normalize;
use crate::number::NumericKind;
use crate::parser::{self, ParseError, Scalar, Variables};
use crate::percent;
use crate::phrases;
use crate::random::RandomContext;
use crate::rates::Rates;
use crate::region::NumberFormat;
use crate::text::{has_number, trim, words};
use crate::tokenizer::{tokenize, Token};
use crate::units::{resolve_expression, Presentation, Quantity, UnitContext, UnitKind};
use crate::weather::{self, WeatherContext};
use std::collections::BTreeSet;

/// Everything a line depends on besides its text and the names above it.
#[derive(Clone, Copy)]
pub struct Context<'a> {
    pub format: &'a NumberFormat,
    pub units: &'a UnitContext,
    pub rates: &'a Rates,
    /// App-global tax settings and optional bundled finance catalogs.
    pub financial: Option<&'a FinancialContext>,
    pub today: Date,
    pub random: Option<&'a RandomContext>,
    /// Shows lone quantities in these units.
    pub local_units: Option<UnitSystem>,
    /// How many decimals token displays use. Answers keep full precision.
    pub decimal_places: usize,
    /// The temporal context: captured instant, local zone, clock style,
    /// preferences. `None` derives a deterministic context from `today`
    /// at 12:00 UTC and the number format.
    pub temporal: Option<&'a crate::temporal::TemporalContext>,
    /// Last-good weather snapshots and failure marks, when supplied.
    pub weather: Option<&'a WeatherContext>,
    /// Last-good place snapshots, pending and failure marks, when supplied.
    pub geo: Option<&'a GeoContext>,

}

impl<'a> Context<'a> {
    /// The default financial context when the caller supplies none.
    pub fn financial(&self) -> &'a FinancialContext {
        self.financial.unwrap_or(&crate::financial::DEFAULTS)
    }

    /// The weather context, or an empty one when the caller supplies none.
    pub fn weather(&self) -> &WeatherContext {
        let context: &WeatherContext = self.weather.unwrap_or(weather::empty_context());
        context
    }

    /// The geography context, or an empty one when the caller supplies none.
    pub fn geo(&self) -> &GeoContext {
        let context: &GeoContext = self.geo.unwrap_or(geo::empty_context());
        context
    }
}

/// `None` for prose. An assignment adds its name to `names`.
pub fn evaluate(line: &str, names: &mut Names, context: &Context) -> Option<Answer> {
    // Weather and geography own only their strict grammars; anything else
    // keeps flowing through the ordinary lanes.
    if let Some(query) = weather::WeatherQuery::parse(line) {
        return weather::eval_weather_line(&query, context.weather(), context.decimal_places);
    }
    if let Some(query) = geo::GeoQuery::parse(line, context.format) {
        return geo::eval_geo_line(&query, context.geo(), context.decimal_places, context.format);
    }
    if let Some(answer) = math_phrases::evaluate(line, names, context) {
        return Some(answer);
    }
    if is_assignment(line) {
        if logic::assigned_name(line).is_some_and(|name| names.is_constant(&name)) {
            return Some(Answer::error("Cannot assign to constant"));
        }
        if let Some(answer) = convert::evaluate(line, context.rates, context.format, context.units) {
            return Some(answer);
        }
        if let Some((name, value)) = assigned_value(line, names, context) {
            return Some(match value {
                Ok(value) => assign(name, value, names),
                Err(message) => Answer::error(message),
            });
        }
    } else if let Some(answer) = phrase(line, names, context) {
        return Some(answer);
    }
    if names.uses_typed(line) {
        return Some(with_names(line, names, context));
    }
    if !is_assignment(line) {
        match money::evaluate(line, names, context.format, context.rates) {
            Money::Amount { value, code } => return Some(Answer::Money { value, code }),
            Money::RatesUnavailable => return Some(Answer::error("Rates unavailable")),
            Money::Malformed => return Some(Answer::invalid()),
            Money::None => {}
        }
    }
    if let Some(answer) = dates::evaluate(line, context.today) {
        return Some(match answer {
            Ok(answer) => Answer::Date { date: answer.date, show_year: answer.show_year },
            Err(()) => Answer::invalid(),
        });
    }
    if logic::has_boolean_shape(line, names) {
        if let Some(answer) = logic::conditional(line, names, context) {
            return Some(answer);
        }
        if !is_assignment(line) {
            if let Some(answer) = logic::evaluate(line, names, context.format) {
                return Some(answer.map_or_else(Answer::error, Answer::Boolean));
            }
        }
    }
    match assignment(line) {
        Some((left, right)) => Some(assign_expression(left, right, names, context)),
        None => expression(line, names, context),
    }
}

/// The lanes that own a whole line and never an assignment.
fn phrase(line: &str, names: &Names, context: &Context) -> Option<Answer> {
    phrases::statistic(line, names, context)
        .or_else(|| crate::temporal::early(line, context))
        .or_else(|| financial::evaluate(line, names, context))
        .or_else(|| crate::temporal::late(line, context))
        .or_else(|| integer::evaluate(line, names, context.format))
        .or_else(|| phrases::pixels(line, context))
        .or_else(|| geo::DMSParse::try_line(line, context.format))
        .or_else(|| phrases::cooking(line, context))
        .or_else(|| phrases::rate(line, context))
        .or_else(|| phrases::price(line, context.units))
        .or_else(|| with_units(line, names, context))
        .or_else(|| convert::evaluate(line, context.rates, context.format, context.units))
        .or_else(|| percent::evaluate(line, names, context, context.rates, context.units))
}

fn with_units(line: &str, names: &Names, context: &Context) -> Option<Answer> {
    if !mixed::has_shape(line, names, context) {
        return None;
    }
    Some(match mixed::evaluate(line, names, context) {
        Some(q) => quantity_answer(&mixed::localized(q, line, context)),
        None => Answer::invalid(),
    })
}

fn quantity_answer(q: &Quantity) -> Answer {
    let is_duration = q.presentation == Presentation::Duration;
    Answer::Number {
        value: if is_duration { duration::round(q.value) } else { round_result(q.value) },
        unit: (!q.is_plain()).then(|| q.unit.label.clone()),
        kind: if is_duration { NumericKind::Duration } else { NumericKind::Plain },
        fraction: None,
    }
}

type Assigned = Result<Value, String>;

/// The typed value on the right of an assignment. `None` leaves plain
/// arithmetic to `assign_expression`.
fn assigned_value(line: &str, names: &Names, context: &Context) -> Option<(String, Assigned)> {
    let (left, right) = assignment(line)?;
    let name = assignable(left)?;
    if is_assignment(right) {
        return None;
    }
    let value = typed_value(right, names, context).or_else(|| {
        // Swift evaluates a named right-hand side only when the left side or
        // the right side actually names a compound value; otherwise a random
        // call in the right side must not run before the assignment falls
        // through to its error.
        if !(name.contains(' ') || names.uses_compound(right)) {
            return None;
        }
        let (value, code) = evaluate_named(right, names, context)?;
        Some(Ok(match code {
            Some(code) => Value::Money { value, code },
            None => Value::plain(value),
        }))
    })?;
    Some((name, value))
}

fn typed_value(text: &str, names: &Names, context: &Context) -> Option<Assigned> {
    let invalid = || Some(Err("Invalid expression".to_owned()));
    if integer::is_integer_syntax(text, names) {
        if let Some(Answer::Integer { value, radix }) = integer::evaluate(text, names, context.format) {
            return Some(Ok(Value::Integer { value, radix }));
        }
    }
    match money::evaluate(text, names, context.format, context.rates) {
        Money::Amount { value, code } => return Some(Ok(Value::Money { value, code })),
        Money::RatesUnavailable => return Some(Err("Rates unavailable".into())),
        Money::Malformed | Money::None => {}
    }
    let (rates, units) = (Rates::default(), UnitContext::default());
    match percent::evaluate(text, names, context, &rates, &units) {
        Some(Answer::Number { value, kind, fraction, .. }) => {
            return Some(Ok(Value::Scalar { value, kind, fraction }));
        }
        Some(Answer::Money { value, code }) => return Some(Ok(Value::Money { value, code })),
        Some(Answer::Error(message)) => return Some(Err(message.into())),
        _ => {}
    }
    if mixed::has_shape(text, names, context) {
        return mixed::evaluate(text, names, context).map_or_else(invalid, |q| Some(Ok(Value::Quantity(q))));
    }
    if !logic::is_likely_boolean(text, names) {
        return None;
    }
    match logic::branch(text, names, context) {
        Some(Answer::Boolean(b)) => Some(Ok(Value::Bool(b))),
        Some(Answer::Number { value, .. }) => Some(Ok(Value::plain(value))),
        _ => invalid(),
    }
}

/// Stores the value and returns what the line shows.
fn assign(name: String, value: Value, names: &mut Names) -> Answer {
    let value = match value {
        Value::Quantity(q) if q.is_plain() => Value::plain(round_result(q.value)),
        value => value,
    };
    names.set(&name, value.clone());
    match value {
        Value::Scalar { value, kind, fraction } => Answer::Variable { name, value, kind, fraction },
        Value::Money { value, code } => Answer::Money { value, code },
        Value::Bool(b) => Answer::Boolean(b),
        Value::Quantity(q) => quantity_answer(&q),
        Value::Integer { value, radix } => Answer::IntegerVariable { name, value, radix },
    }
}

fn assign_expression(left: &str, right: &str, names: &mut Names, context: &Context) -> Answer {
    let name = trim(left);
    if !is_identifier(name) {
        return Answer::error("Invalid assignment");
    }
    if names.is_constant(name) {
        return Answer::error("Cannot assign to constant");
    }
    let text = normalize(trim(right), context.format);
    if text.is_empty() {
        return Answer::error("Missing expression");
    }
    if let Some(Answer::Integer { value, radix }) = integer::evaluate(&text, names, context.format) {
        return assign(name.into(), Value::Integer { value, radix }, names);
    }
    let (value, kind) = match parser::evaluate(&text, &names.variables(), context.format, context.random) {
        Ok(answer) => answer,
        Err(error) => match without_prose(&text, &names.scalars(), context) {
            Some(value) if !functions::has_call_head(right) => (value, NumericKind::Plain),
            _ => return Answer::error(error.to_string()),
        },
    };
    assign(name.into(), Value::Scalar { value: round_result(value), kind, fraction: None }, names)
}

/// Plain arithmetic. Without a digit it must be made of known names.
fn expression(line: &str, names: &Names, context: &Context) -> Option<Answer> {
    let text = normalize(trim(line), context.format);
    let variables = names.variables();
    let evaluate = || parser::evaluate(&text, &variables, context.format, context.random);
    let answer = |(value, kind)| Some(Answer::of_kind(round_result(value), kind));
    if text.is_empty() {
        return None;
    }
    if !has_number(&text) {
        let tokens = tokenize(&text, context.format).ok()?;
        let mut identifiers = tokens.iter().filter_map(|t| match t {
            Token::Identifier(word) => Some(variables.contains_key(word).then_some(()).ok_or(word)),
            _ => None,
        });
        let is_readable = identifiers.clone().any(|i| i.is_ok())
            && identifiers.all(|i| i.is_ok() || i.is_err_and(|word| functions::is_known(word)));
        return is_readable.then(evaluate)?.ok().and_then(answer);
    }
    let result: Result<_, ParseError> = evaluate();
    if let Ok(value) = result {
        return answer(value);
    }
    let cleaned = || without_prose(&text, &names.scalars(), context);
    match cleaned().filter(|_| !functions::has_call_head(line)) {
        Some(value) => answer((value, NumericKind::Plain)),
        None => Some(Answer::invalid()),
    }
}

/// `5 apples + 3 pears`: drops words that name nothing, unless one of them
/// would change the answer.
fn without_prose(line: &str, variables: &Variables, context: &Context) -> Option<f64> {
    if has_meaningful_word(line, variables) {
        return None;
    }
    let mut text = line.to_owned();
    for range in words(line).into_iter().rev() {
        if !variables.contains_key(&line[range.clone()]) {
            text.replace_range(range, "");
        }
    }
    parser::evaluate(trim(&text), variables, context.format, None).ok().map(|(value, _)| value)
}

#[rustfmt::skip]
const MEANINGFUL_WORDS: &[&str] = &[
    "sqrt", "cbrt", "ln", "log10", "sin", "cos", "tan", "asin", "acos", "atan", "pow", "stdev",
    "pi", "tau", "dozen", "hundred", "thousand", "million", "billion", "trillion",
];

/// Functions, constants, multiplier words, clock times and numbers like
/// `1e3` left over from a failed expression.
fn has_meaningful_word(line: &str, variables: &Variables) -> bool {
    let is_known = |word: &str| {
        !variables.contains_key(word) && MEANINGFUL_WORDS.contains(&word.to_lowercase().as_str())
    };
    if words(line).into_iter().any(|range| is_known(&line[range])) {
        return true;
    }
    let bytes = line.as_bytes();
    let inside = |i: usize| bytes.get(i).is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
    (0..bytes.len()).filter(|&i| bytes[i].is_ascii_digit()).any(|i| {
        let rest = line[i + 1..].trim_start().to_ascii_lowercase();
        let mark = ["am", "pm", "a.m.", "p.m."].iter().find(|m| rest.starts_with(**m));
        let is_clock = mark.is_some_and(|m| {
            !rest[m.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        });
        is_clock || (!i.checked_sub(1).is_some_and(inside) && is_scientific(&bytes[i..]))
    })
}

/// `2e5`, `1.5E-3` up to a word boundary.
fn is_scientific(bytes: &[u8]) -> bool {
    let digits = |from: usize| from + bytes[from..].iter().take_while(|b| b.is_ascii_digit()).count();
    let mut i = digits(0);
    if bytes.get(i) == Some(&b'.') {
        i = digits(i + 1);
    }
    if !matches!(bytes.get(i), Some(b'e' | b'E')) {
        return false;
    }
    i += 1;
    i += usize::from(matches!(bytes.get(i), Some(b'+' | b'-')));
    let end = digits(i);
    end > i && !bytes.get(end).is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

/// An expression over names, strictly: any other word fails it. Returns the
/// currency when an amount of money took part.
pub fn evaluate_named(line: &str, names: &Names, context: &Context) -> Option<(f64, Option<String>)> {
    let found = names.find(line);
    let codes: BTreeSet<String> = found
        .iter()
        .filter_map(|m| match &m.entry.value {
            Value::Money { value, code } if value.is_finite() => Some(code.to_uppercase()),
            _ => None,
        })
        .collect();
    if codes.len() > 1 || (!codes.is_empty() && functions::has_call_head(line)) {
        return None;
    }
    let (text, variables) = names.bind(line, |value| value.amount().map(Scalar::plain));
    let text = normalize(trim(&text), context.format);
    let is_known =
        |word: &str| word == "of" || variables.contains_key(word) || functions::is_known(word);
    let tokens = tokenize(&text, context.format).ok()?;
    if tokens.iter().any(|t| matches!(t, Token::Identifier(word) if !is_known(word))) {
        return None;
    }
    let (value, _) = parser::evaluate(&text, &variables, context.format, context.random).ok()?;
    value.is_finite().then(|| (round_result(value), codes.into_iter().next()))
}

/// A line with constants, names of several words, money or booleans.
fn with_names(line: &str, names: &Names, context: &Context) -> Answer {
    if let Some(answer) = convert_named(line, names, context.rates) {
        return answer;
    }
    if let Some((value, code)) = evaluate_named(line, names, context) {
        return match code {
            Some(code) => Answer::Money { value, code },
            None => Answer::number(value, None),
        };
    }
    match money::evaluate(line, names, context.format, context.rates) {
        Money::Amount { value, code } => return Answer::Money { value, code },
        Money::RatesUnavailable => return Answer::error("Rates unavailable"),
        Money::Malformed | Money::None => {}
    }
    match logic::evaluate(line, names, context.format) {
        Some(answer) => answer.map_or_else(Answer::error, Answer::Boolean),
        None => Answer::invalid(),
    }
}

/// `rent in EUR`, where `rent` is money.
fn convert_named(line: &str, names: &Names, rates: &Rates) -> Option<Answer> {
    let found = names.find(line);
    let [only] = &found[..] else { return None };
    let Value::Money { value, code } = &only.entry.value else { return None };
    if !line[..only.range.start].bytes().all(|b| b == b' ') {
        return None;
    }
    let rest = trim(&line[only.range.end..]);
    let target = ["to", "in"].iter().find_map(|word| crate::text::strip_prefix(rest, word))?;
    let unit = Some(trim(target)).filter(|u| target.starts_with(char::is_whitespace) && u.contains(char::is_alphabetic))?;
    if resolve_expression(code).is_none() {
        return Some(Answer::error("Invalid conversion"));
    }
    let Some(to) = resolve_expression(unit) else { return Some(Answer::error("Unknown units")) };
    if !matches!(to.kind, UnitKind::Currency(_)) {
        return Some(Answer::error("Invalid conversion"));
    }
    let Some(rate) = rates.rate(code, &to.label) else { return Some(Answer::error("Rates unavailable")) };
    let converted = value * rate;
    Some(if converted.is_finite() {
        Answer::number(round_result(converted), Some(to.label))
    } else {
        Answer::error("Invalid conversion")
    })
}
