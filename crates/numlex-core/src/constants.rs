//! Constants: the rows edited in Settings, turned into names every sheet
//! knows. A row that cannot be used is reported and left out.

use crate::currency;
use crate::dates;
use crate::duration::Part;
use crate::functions;
use crate::line::{evaluate_named, Context};
use crate::logic::is_assignment;
use crate::money::{self, Money};
use crate::names::{assignable, key, Names, Value};
use crate::rates::Rates;
use crate::text::{trim, words};
use crate::units::{catalog, CURRENCY_CODES};
use std::collections::HashSet;
use std::sync::LazyLock;

pub const MAX_ROWS: usize = 100;
const LONGEST_VALUE: usize = 256;

#[derive(Debug, Clone, PartialEq)]
pub struct ConstantRow {
    pub name: String,
    /// A number, a percentage or an amount of money, also computed from
    /// other constants: `12 * rent`.
    pub value: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ConstantStatus {
    Active(Value),
    Empty,
    Incomplete,
    InvalidName,
    Duplicate,
    Reserved,
    InvalidValue,
    UnknownName,
    Cycle,
    ExceedsLimit,
}

/// One status per row, in order, and the constants that can be used.
/// Constants never depend on exchange rates or on chance.
pub fn resolve(rows: &[ConstantRow], context: &Context) -> (Vec<ConstantStatus>, Names) {
    use ConstantStatus::*;
    let rates = Rates::default();
    let context = &Context { rates: &rates, random: None, ..*context };
    let used = &rows[..rows.len().min(MAX_ROWS)];
    let names: Vec<Option<String>> = used.iter().map(|row| assignable(&row.name)).collect();
    let keys: Vec<Option<String>> = names.iter().map(|name| name.as_deref().map(key)).collect();
    let mut status: Vec<Option<ConstantStatus>> = used
        .iter()
        .zip(&keys)
        .map(|(row, key)| match (trim(&row.name).is_empty(), trim(&row.value).is_empty()) {
            (true, true) => Some(Empty),
            (false, false) => match key {
                None => Some(InvalidName),
                Some(name) if is_reserved(name) => Some(Reserved),
                Some(_) if keys.iter().filter(|other| *other == key).count() > 1 => Some(Duplicate),
                Some(_) if row.value.chars().count() > LONGEST_VALUE || is_assignment(&row.value) => Some(InvalidValue),
                Some(_) => None,
            },
            _ => Some(Incomplete),
        })
        .collect();

    let mut constants = Names::default();
    let pending = |status: &[Option<ConstantStatus>]| -> Vec<usize> {
        (0..used.len()).filter(|&i| status[i].is_none()).collect()
    };
    loop {
        // Every name that may still get a value, so that it is recognized.
        let mut known = constants.clone();
        let waiting = pending(&status);
        for name in waiting.iter().filter_map(|&i| names[i].as_deref()) {
            known.set(name, Value::plain(0.0));
        }
        let mut progress = false;
        for i in waiting {
            let value = &used[i].value;
            let uses_waiting = known.find(value).iter().any(|found| !constants.contains(&found.entry.name));
            let resolved = if has_unknown_word(value, &known) {
                UnknownName
            } else if uses_waiting {
                continue;
            } else {
                evaluate(value, &constants, context).map_or(InvalidValue, Active)
            };
            if let (Active(value), Some(name)) = (&resolved, &names[i]) {
                constants.set_constant(name, value.clone());
            }
            status[i] = Some(resolved);
            progress = true;
            // The names known above are out of date now.
            break;
        }
        if !progress {
            break;
        }
    }
    // Only circles are left, and rows that lead into one.
    let mut status: Vec<_> = status.into_iter().map(|status| status.unwrap_or(Cycle)).collect();
    status.resize(rows.len(), ExceedsLimit);
    (status, constants)
}

fn evaluate(value: &str, constants: &Names, context: &Context) -> Option<Value> {
    match money::evaluate(value, constants, context.format, context.rates) {
        Money::Amount { value, code } => return Some(Value::Money { value, code }),
        Money::RatesUnavailable | Money::Malformed => return None,
        Money::None => {}
    }
    let (value, code) = evaluate_named(value, constants, context)?;
    Some(match code {
        Some(code) => Value::Money { value, code },
        None => Value::plain(value),
    })
}

fn has_unknown_word(value: &str, known: &Names) -> bool {
    let mut covered: Vec<_> = known.find(value).into_iter().map(|found| found.range).collect();
    covered.extend(currency::mentions(value).into_iter().map(|mention| mention.range));
    words(value).into_iter().any(|word| {
        let text = value[word.clone()].to_lowercase();
        let is_call = functions::is_known(&text) && value[word.end..].trim_start().starts_with('(');
        let is_covered = covered.iter().any(|range| range.start <= word.start && word.end <= range.end);
        !(is_covered || is_call || text == "of" || money::is_neutral(&text) || money::is_time_word(&text))
    })
}

/// Words that already mean something.
static RESERVED: LazyLock<HashSet<String>> = LazyLock::new(|| {
    let units = catalog::all().iter().flat_map(|unit| unit.aliases.iter().chain([&unit.label]));
    let markers = currency::MARKERS.iter().map(|(marker, _)| marker);
    let words = ["to", "in", "of", "per", "as", "today", "tomorrow", "yesterday"];
    units.chain(CURRENCY_CODES).chain(markers).chain(&words).map(|word| key(word)).collect()
});

fn is_reserved(name: &str) -> bool {
    RESERVED.contains(name) || dates::month_named(name).is_some() || Part::named(name).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dates::Date;
    use crate::region::NumberFormat;
    use crate::units::UnitContext;

    #[test]
    fn resolves_rows_in_any_order() {
        use ConstantStatus::*;
        let row = |(name, value): &(&str, &str)| ConstantRow { name: (*name).into(), value: (*value).into() };
        let rows: Vec<_> = [
            ("yearly", "12 * rent"),
            ("rent", "$900"),
            ("vat", "19%"),
            ("", ""),
            ("half", ""),
            ("km", "5"),
            ("march", "5"),
            ("Double", "1"),
            ("double", "2"),
            ("loop", "circle + 1"),
            ("circle", "loop + 1"),
            ("broken", "something"),
            ("cut", "5 +"),
            ("5x", "5"),
            ("root", "sqrt(16)"),
        ]
        .iter()
        .map(row)
        .collect();
        let context = Context {
            format: &NumberFormat::legacy(),
            units: &UnitContext::default(),
            rates: &Rates::default(),
            financial: None,
            today: Date::new(2026, 1, 5),
            random: None,
            local_units: None,
            decimal_places: 10,
            temporal: None,
            weather: None,
            geo: None,
        };
        let (status, names) = resolve(&rows, &context);
        let money = |value| Active(Value::Money { value, code: "USD".into() });
        assert_eq!(status[0], money(10800.0));
        assert_eq!(status[1], money(900.0));
        assert_eq!(status[2], Active(Value::plain(0.19)));
        assert_eq!(
            status[3..],
            [
                Empty, Incomplete, Reserved, Reserved, Duplicate, Duplicate, Cycle, Cycle, UnknownName, InvalidValue,
                InvalidName, Active(Value::plain(4.0))
            ]
        );
        assert!(names.is_constant("Rent") && !names.contains("broken"));
    }
}
