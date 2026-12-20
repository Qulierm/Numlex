//! The unit after `to` or `in`.

use super::catalog::normalize;
use super::{Quantity, Unit, UnitContext};
use crate::rates::Rates;

/// `ms` is milliseconds, unless the value being converted is a speed.
const SHORTHAND: &[(&str, &str)] = &[("ms", "m/s")];

pub fn resolve_target(
    text: &str,
    source: Option<&Quantity>,
    units: &UnitContext,
    rates: &Rates,
) -> Option<Unit> {
    let resolve = |text: &str| units.resolve_expression(text).or_else(|| units.resolve_label(text));
    let ordinary = resolve(text);
    let Some(source) = source else { return ordinary };
    let fits = |unit: &Unit| source.converted(unit, rates).is_ok();
    if ordinary.as_ref().is_some_and(fits) {
        return ordinary;
    }
    let name = normalize(text);
    let shorthand = SHORTHAND.iter().find(|(short, _)| *short == name);
    shorthand.and_then(|(_, long)| resolve(long)).filter(fits).or(ordinary)
}
