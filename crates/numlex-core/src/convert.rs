//! `100 km to miles`, `$50 in EUR`.

use crate::answer::Answer;
use crate::currency;
use crate::format::{round_result, shortest};
use crate::rates::Rates;
use crate::region::NumberFormat;
use crate::text::{is_number, is_space, trim};
use crate::units::{resolve_target, Quantity, Unit, UnitContext, UnitKind};
use std::ops::Range;

/// The one place values change units. Linear units need the same dimensions
/// and family; currencies need a rate.
pub fn convert_value(value: f64, from: &Unit, to: &Unit, rates: &Rates) -> Option<f64> {
    if from.same_as(to) {
        return Some(value);
    }
    let converted = match (from.kind, to.kind) {
        (UnitKind::Temperature(a), UnitKind::Temperature(b)) => b.from_kelvin(a.to_kelvin(value)),
        (UnitKind::Currency(a), UnitKind::Currency(b)) => value * rates.rate(a, b)?,
        (
            UnitKind::Fuel { factor: fa, reciprocal: ra },
            UnitKind::Fuel { factor: fb, reciprocal: rb },
        ) => {
            let consumption = if ra { 1.0 / (value * fa) } else { value * fa };
            if !consumption.is_finite() || consumption <= 0.0 {
                return None;
            }
            if rb { 1.0 / (consumption * fb) } else { consumption / fb }
        }
        (UnitKind::Factor(a, fa), UnitKind::Factor(b, fb))
            if a == b && from.family == to.family && fb.is_finite() && fb > 0.0 =>
        {
            value * fa / fb
        }
        _ => return None,
    };
    converted.is_finite().then_some(converted)
}

/// The parts of a conversion line, as byte ranges for highlighting.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub symbol: Option<Range<usize>>,
    pub number: Range<usize>,
    pub from: Option<Range<usize>>,
    pub to: Range<usize>,
    pub value: f64,
}

pub fn shape(line: &str, format: &NumberFormat) -> Option<Shape> {
    let keyword = keyword(line)?;
    let symbol = currency::marker_at(line, 0).filter(|marker| {
        line[marker.len()..].starts_with(|c: char| c.is_ascii_digit() || c == '.')
    });
    let start = symbol.map_or(0, str::len);
    let (value, length) = leading_number(&line[start..], format)?;
    let after = start + length;
    if !line[after..].starts_with([' ', '\t']) {
        return None;
    }
    let trimmed = |range: Range<usize>| {
        let text = line.get(range.clone())?;
        let begin = range.start + text.len() - text.trim_start_matches(is_space).len();
        Some(begin..begin + trim(text).len())
    };
    let has_letter = |range: &Range<usize>| line[range.clone()].contains(char::is_alphabetic);
    // The keyword stays a word of its own: `12 to cm` has no source unit.
    let from = if keyword.start > after { trimmed(after..keyword.start)? } else { after..after };
    if symbol.is_none() && !has_letter(&from) {
        return None;
    }
    let to = trimmed(keyword.end..line.len())?;
    has_letter(&to).then(|| Shape {
        symbol: symbol.map(|s| 0..s.len()),
        number: start..after,
        from: (!from.is_empty()).then_some(from),
        to,
        value,
    })
}

/// The single `to` or `in`. In `3 in to cm` the `in` is inches.
fn keyword(line: &str) -> Option<Range<usize>> {
    let find = |word: &str| -> Vec<Range<usize>> {
        let pattern = format!(" {word} ");
        let lower = line.to_ascii_lowercase();
        lower.match_indices(&pattern).map(|(i, _)| i + 1..i + 1 + word.len()).collect()
    };
    let (to, ins) = (find("to"), find("in"));
    match (&to[..], &ins[..]) {
        ([to], ins) if ins.iter().all(|i| i.start < to.start) => Some(to.clone()),
        ([], [only]) => Some(only.clone()),
        _ => None,
    }
}

/// The number a line starts with and its length in bytes.
fn leading_number(text: &str, format: &NumberFormat) -> Option<(f64, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let digit = |i: usize| chars.get(i).is_some_and(|c| is_number(*c));
    let group_of_three = |i: usize| digit(i + 1) && digit(i + 2) && digit(i + 3) && !digit(i + 4);
    let comma = format.decimal_comma();
    let is_group = |c: char| {
        (!comma && c == ',')
            || (!format.legacy && (c == format.grouping_separator || format.input_grouping.contains(&c)))
    };
    let mut i = usize::from(matches!(chars.first(), Some('+' | '-')));
    if !digit(i) {
        return None;
    }
    while digit(i) {
        i += 1;
    }
    while let Some(&c) = chars.get(i) {
        if (is_group(c) || (comma && c == '.')) && group_of_three(i) {
            i += 4;
        } else if c == '.' || (comma && c == ',') {
            if !digit(i + 1) && i + 1 < chars.len() {
                break;
            }
            i += 1;
            while digit(i) {
                i += 1;
            }
        } else if matches!(c, 'e' | 'E') {
            let j = i + 1 + usize::from(matches!(chars.get(i + 1), Some('-' | '+')));
            if !digit(j) {
                break;
            }
            i = j;
            while digit(i) {
                i += 1;
            }
        } else {
            break;
        }
    }
    let plain: String = chars[..i].iter().filter(|c| !is_group(**c)).collect();
    let value = plain.replace(',', ".").parse().ok().filter(|v: &f64| v.is_finite())?;
    Some((value, chars[..i].iter().map(|c| c.len_utf8()).sum()))
}

/// Evaluates a conversion line. A line of that shape that cannot be converted
/// is an error: its leading number alone would be a wrong answer.
pub fn evaluate(
    line: &str,
    rates: &Rates,
    format: &NumberFormat,
    units: &UnitContext,
) -> Option<Answer> {
    let line = trim(line);
    let shape = shape(line, format)?;
    Some(convert(line, &shape, rates, units).unwrap_or_else(Answer::error))
}

fn convert(line: &str, shape: &Shape, rates: &Rates, units: &UnitContext) -> Result<Answer, &'static str> {
    let value = shape.value;
    let read = |range: &Range<usize>| units.resolve_expression(&line[range.clone()]);
    let explicit = match &shape.from {
        Some(range) => Some(read(range).ok_or("Unknown units")?),
        None => None,
    };
    let implied = shape
        .symbol
        .as_ref()
        .and_then(|range| currency::code_for_marker(&line[range.clone()]))
        .map(|code| units.resolve_expression(code).ok_or("Unknown units"))
        .transpose()?;
    let from = match (implied, explicit) {
        (Some(implied), Some(explicit)) if implied.kind != explicit.kind => {
            return Err("Incompatible units");
        }
        (Some(unit), _) | (None, Some(unit)) => unit,
        (None, None) => return Err("Unknown units"),
    };
    let source = Quantity::new(value, from.clone());
    let to = resolve_target(&line[shape.to.clone()], Some(&source), units, rates).ok_or("Unknown units")?;
    match convert_value(value, &from, &to, rates) {
        Some(value) => Ok(Answer::number(round_result(value), Some(to.label))),
        None if matches!((from.kind, to.kind), (UnitKind::Currency(_), UnitKind::Currency(_))) => {
            Err("Rates unavailable")
        }
        None => Err("Incompatible units"),
    }
}

/// A conversion that starts with a linked answer, given the value and unit
/// that answer carries and the text after it: `<answer> to kg`.
pub fn evaluate_linked(
    rest: &str,
    value: f64,
    carried: Option<&str>,
    rates: &Rates,
    format: &NumberFormat,
    units: &UnitContext,
) -> Option<Answer> {
    let rest = trim(rest);
    if !value.is_finite() || !rest.contains(char::is_alphabetic) {
        return None;
    }
    let mut number = shortest(value);
    if format.decimal_comma() {
        number = number.replace('.', ",");
    }
    let run = |line: String| evaluate(&line, rates, format, units);
    let Some(carried) = carried.filter(|u| !u.is_empty()) else {
        return run(format!("{number} {rest}"));
    };
    let unit = units.resolve_label(trim(carried));
    // The line may name the unit again: `<answer in mg> mg to kg`.
    let probe = format!("1 {rest}");
    let repeated = shape(&probe, format).and_then(|s| s.from).map(|range| probe[range].to_owned());
    if let Some(repeated) = repeated {
        if repeated.to_lowercase() == trim(carried).to_lowercase() {
            return run(format!("{number} {rest}"));
        }
        if let (Some(typed), Some(unit)) = (units.resolve_expression(&repeated), &unit) {
            if !typed.same_as(unit) {
                return Some(Answer::error("Incompatible units"));
            }
            return run(format!("{number} {rest}"));
        }
    }
    // After inches a lone `in` is the keyword, not a second unit.
    if let Some((word, target)) = rest.split_once(char::is_whitespace) {
        let inches = UnitContext::default().resolve_label("in");
        let is_inch = unit.zip(inches).is_some_and(|(unit, inch)| unit.same_as(&inch));
        if is_inch && word.eq_ignore_ascii_case("in") && !trim(target).is_empty() {
            return run(format!("{number} {carried} to {}", trim(target)));
        }
    }
    run(format!("{number} {carried} {rest}"))
}
