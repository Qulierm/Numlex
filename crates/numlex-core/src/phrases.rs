//! Short sentences with one meaning each: pixels at a density, cooking
//! volumes, rates, prices and statistics.

use crate::answer::Answer;
use crate::currency;
use crate::format::round_result;
use crate::line::Context;
use crate::mixed::{self, Token};
use crate::names::Names;
use crate::parser;
use crate::region::NumberFormat;
use crate::statistics;
use crate::text::{strip_prefix, trim};
use crate::units::{dims, resolve_expression, Dims, Family, Unit, UnitContext};

const INCH: f64 = 0.0254;
const LENGTH: Dims = dims(1, 0, 0, 0, 0);
const MASS: Dims = dims(0, 1, 0, 0, 0);
const VOLUME: Dims = dims(3, 0, 0, 0, 0);

fn tokens(line: &str, context: &Context) -> Option<Vec<Token>> {
    let tokens = mixed::tokenize(trim(line), context.format, context.units)?;
    Some(tokens.into_iter().map(|(token, _)| token).collect())
}

fn is_target(word: &str) -> bool {
    matches!(word, "in" | "as" | "to")
}

fn number(value: f64, unit: &Unit) -> Answer {
    Answer::number(round_result(value), Some(unit.label.clone()).filter(|l| !l.is_empty()))
}

/// `5 cm in px at 300 ppi`, `1200 px at 300 ppi in cm`.
pub fn pixels(line: &str, context: &Context) -> Option<Answer> {
    use Token::{Number, Quantity as Q, Unit as U, Word};
    let is_length = |u: &Unit| u.is_linear() && u.dims() == LENGTH;
    let invalid = || Some(Answer::error("Invalid ppi"));
    match &tokens(line, context)?[..] {
        [Q(q), Word(to), U(px), Word(at), Number(ppi), Word(ppi_word)]
            if is_length(&q.unit) && is_target(to) && px.family == Family::Pixels && at == "at" && ppi_word == "ppi" =>
        {
            if *ppi <= 0.0 {
                return invalid();
            }
            let Some(metres) = q.base_value() else { return Some(Answer::invalid()) };
            let value = metres * ppi / INCH;
            if value.is_finite() { Some(Answer::number(round_result(value), Some("px".into()))) } else { invalid() }
        }
        [Q(q), Word(at), Number(ppi), Word(ppi_word), Word(to), target]
            if q.unit.family == Family::Pixels && at == "at" && ppi_word == "ppi" && is_target(to) =>
        {
            let unit = match target {
                Q(q) => q.unit.clone(),
                U(unit) => unit.clone(),
                Word(word) if word == "in" => context.units.resolve_expression("in")?,
                _ => return None,
            };
            if !is_length(&unit) {
                return None;
            }
            let value = q.value * INCH / ppi / unit.to_base();
            if *ppi > 0.0 && value.is_finite() { Some(number(value, &unit)) } else { invalid() }
        }
        _ => None,
    }
}

/// Kilograms per cubic metre, from common weights of a cup.
#[rustfmt::skip]
const DENSITIES: &[(&str, f64)] = &[
    ("water", 1_000.0), ("flour", 528.3), ("sugar", 845.4), ("brownsugar", 930.3),
    ("icingsugar", 507.2), ("salt", 1_153.9), ("butter", 959.4), ("honey", 1_437.1),
    ("milk", 1_031.3), ("oil", 921.4), ("rice", 782.0), ("cornstarch", 541.0), ("oats", 338.2),
    ("cocoa", 359.3), ("chocolate", 718.5), ("peanutbutter", 1_090.5), ("creamcheese", 976.4),
    ("yogurt", 1_035.6), ("applesauce", 1_031.3), ("cornmeal", 613.1), ("yeast", 450.0),
];

fn density(words: &[Token]) -> Option<f64> {
    let words = words.iter().map(|t| if let Token::Word(word) = t { Some(word.as_str()) } else { None });
    let name = words.collect::<Option<Vec<_>>>()?.concat().to_lowercase().replace('-', "");
    DENSITIES.iter().find(|(n, _)| *n == name).map(|(_, density)| *density)
}

/// `2 cups of flour in g`.
pub fn cooking(line: &str, context: &Context) -> Option<Answer> {
    let tokens = tokens(line, context)?;
    let [Token::Quantity(q), Token::Of, words @ .., Token::Word(to), Token::Unit(target)] = &tokens[..] else {
        return None;
    };
    let is = |u: &Unit, dims| u.is_linear() && u.dims() == dims;
    let from_mass = is(&q.unit, MASS);
    let measurable = (from_mass || is(&q.unit, VOLUME)) && (is(target, MASS) || is(target, VOLUME));
    if !matches!(words.len(), 1 | 2) || !is_target(to) || !measurable {
        return None;
    }
    let density = density(words)?;
    let Some(base) = q.base_value() else { return Some(Answer::error("Incompatible units")) };
    let value = match (from_mass, is(target, MASS)) {
        (true, false) => base / density,
        (false, true) => base * density,
        _ => base,
    } / target.to_base();
    Some(if value.is_finite() { number(value, target) } else { Answer::invalid() })
}

/// `100 km in 2 h`: how much of the first per one of the second.
pub fn rate(line: &str, context: &Context) -> Option<Answer> {
    let tokens = tokens(line, context)?;
    let [Token::Quantity(a), Token::Word(word), Token::Quantity(b)] = &tokens[..] else { return None };
    if word != "in" {
        return None;
    }
    Some(match a.divide(b) {
        Ok(q) => Answer::number(round_result(q.value), Some(q.unit.label)),
        Err(_) => Answer::error("Incompatible units"),
    })
}

/// `3 kg at $4 per lb`.
pub fn price(line: &str, units: &UnitContext) -> Option<Answer> {
    let (left, right) = trim(line).split_once(" at ")?;
    let (count, unit) = trim(left).split_once(' ').filter(|(count, _)| !count.is_empty())?;
    let (money, per) = trim(right).split_once(" per ")?;
    let mixed_signs = count.contains(',') && count.contains('.');
    let count: f64 = count.replace(',', "").parse().ok().filter(|v: &f64| v.is_finite() && !mixed_signs)?;
    let unit = units.resolve_expression(unit).filter(Unit::is_linear)?;
    let (price, code) = amount_of_money(trim(money))?;
    let per = units.resolve_expression(trim(per)).filter(Unit::is_linear)?;
    if unit.dims() != per.dims() || unit.to_base() <= 0.0 || per.to_base() <= 0.0 {
        return Some(Answer::error("Incompatible units"));
    }
    let value = count * unit.to_base() / per.to_base() * price;
    Some(if value.is_finite() { Answer::Money { value, code } } else { Answer::invalid() })
}

/// `$4.50` or `EUR 4.50`.
fn amount_of_money(text: &str) -> Option<(f64, String)> {
    let read = |text: &str| -> Option<f64> {
        let is_decimal = !text.contains('.') && text.rsplit(',').next().is_some_and(|tail| tail.chars().count() != 3);
        text.replace(',', if is_decimal { "." } else { "" }).parse().ok().filter(|v: &f64| v.is_finite())
    };
    if let Some(marker) = currency::marker_at(text, 0) {
        let amount = text[marker.len()..].split(' ').next().and_then(read);
        if let Some(amount) = amount {
            return Some((amount, currency::code_for_marker(marker)?.to_owned()));
        }
    }
    let (code, amount) = text.split_once(' ')?;
    let code = Some(code.to_uppercase()).filter(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_alphabetic()))?;
    let amount = read(amount)?;
    resolve_expression(&code).map(|_| (amount, code))
}

/// A number typed in a phrase, with its separators.
pub fn read_number(text: &str, format: &NumberFormat) -> Option<f64> {
    let text = trim(text);
    if text.chars().count() > 40 {
        return None;
    }
    let is_group = |c: char| {
        c == format.grouping_separator || (!format.decimal_comma() && (c == ',' || format.input_grouping.contains(&c)))
    };
    let is_group = |c: char| if format.legacy { c == ',' } else { is_group(c) };
    let plain: String = text.chars().filter(|c| !is_group(*c)).collect();
    let plain = if format.decimal_comma() { plain.replace(',', ".") } else { plain };
    let is_number = plain.bytes().all(|b| b.is_ascii_digit() || b"+-.eE".contains(&b));
    plain.parse().ok().filter(|v: &f64| is_number && v.is_finite())
}

/// `median of 1, 2, 3`, `random number between 1 and 6`.
pub fn statistic(line: &str, names: &Names, context: &Context) -> Option<Answer> {
    let line = trim(line);
    if let Some(rest) = strip_prefix(line, "random number between ") {
        let random = context.random?;
        let bounds = || {
            let at = rest.to_ascii_lowercase().find(" and ")?;
            let read = |text: &str| read_number(text, context.format);
            statistics::rand_bounds(read(&rest[..at])?, read(&rest[at + 5..])?)
        };
        return Some(match bounds() {
            Some((low, high)) => Answer::number(random.next_sample(low, high) as f64, None),
            None => Answer::invalid(),
        });
    }
    let answer = |list: &str, of: fn(&[f64]) -> Option<f64>| {
        let values = read_list(list, names, context);
        let value = values.filter(|v| !v.is_empty()).and_then(|v| of(&v)).filter(|v| v.is_finite());
        Some(value.map_or_else(Answer::invalid, |v| Answer::number(round_result(v), None)))
    };
    if let Some(list) = strip_prefix(line, "median of ") {
        answer(list, statistics::median)
    } else if let Some(list) = strip_prefix(line, "count of ") {
        answer(list, |values| Some(values.len() as f64))
    } else {
        answer(strip_prefix(line, "standard deviation of ")?, statistics::stdev)
    }
}

/// Numbers or expressions between argument separators; `None` when one of
/// them cannot be read.
fn read_list(list: &str, names: &Names, context: &Context) -> Option<Vec<f64>> {
    let variables = names.scalars();
    let read = |item: &str| {
        read_number(item, context.format).or_else(|| {
            let (value, _) = parser::evaluate(item, &variables, context.format, context.random).ok()?;
            Some(value).filter(|v| v.is_finite())
        })
    };
    list.split(context.format.argument_separator()).map(read).collect()
}
