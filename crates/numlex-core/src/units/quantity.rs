//! A number with a unit. Incompatible operands are errors, never a guess.

use super::catalog::{self, positive, resolve_expression, resolve_label};
use super::{dims, Dims, Family, Unit, UnitDef, UnitKind};
use crate::convert::convert_value;
use crate::rates::Rates;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuantityError {
    NonFinite,
    Incompatible,
    ExponentOverflow,
    DivisionByZero,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Presentation {
    #[default]
    Standard,
    /// `1 h 30 min`.
    Duration,
    /// `10%`: added to a quantity, it is a share of that quantity.
    Percent,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Quantity {
    pub value: f64,
    pub unit: Unit,
    pub presentation: Presentation,
}

type Answer = Result<Quantity, QuantityError>;

const SPEED: Dims = dims(1, 0, -1, 0, 0);
const ENERGY: Dims = dims(2, 1, -2, 0, 0);
const POWER: Dims = dims(2, 1, -3, 0, 0);
const DENSITY: Dims = dims(-3, 1, 0, 0, 0);

/// Physical dimensions plus exponents of custom ones, sorted by axis.
#[derive(Debug, Clone, PartialEq)]
struct Signature {
    base: Dims,
    custom: Vec<(usize, i8)>,
}

impl Signature {
    fn of(unit: &Unit) -> Signature {
        match unit.axis {
            Some(axis) => Signature { base: Dims::ZERO, custom: vec![(axis, 1)] },
            None => Signature { base: unit.dims(), custom: vec![] },
        }
    }

    fn is_zero(&self) -> bool {
        self.base == Dims::ZERO && self.custom.is_empty()
    }

    fn combine(&self, other: &Signature, divide: bool) -> Result<Signature, QuantityError> {
        let base = if divide { self.base.minus(other.base) } else { self.base.plus(other.base) };
        let mut custom = self.custom.clone();
        for &(axis, n) in &other.custom {
            let n = if divide { -n } else { n };
            match custom.iter_mut().find(|(a, _)| *a == axis) {
                Some((_, sum)) => *sum = sum.checked_add(n).ok_or(QuantityError::ExponentOverflow)?,
                None => custom.push((axis, n)),
            }
        }
        custom.retain(|&(_, n)| n != 0);
        custom.sort_unstable();
        Ok(Signature { base: base.ok_or(QuantityError::ExponentOverflow)?, custom })
    }
}

fn finite(v: f64) -> Result<f64, QuantityError> {
    if v.is_finite() { Ok(v) } else { Err(QuantityError::NonFinite) }
}

fn factor(v: f64) -> Result<f64, QuantityError> {
    positive(v).ok_or(QuantityError::NonFinite)
}

/// Compound labels get brackets inside a longer one.
fn bracket(label: &str) -> String {
    if label.contains(['/', '·']) { format!("({label})") } else { label.into() }
}

impl Quantity {
    pub fn new(value: f64, unit: Unit) -> Quantity {
        Quantity { value, unit, presentation: Presentation::Standard }
    }

    pub fn plain(value: f64) -> Quantity {
        let unit = Unit::linear(Dims::ZERO, 1.0, Family::None, String::new());
        Quantity::new(value, Unit { name: "1".into(), ..unit })
    }

    pub fn is_plain(&self) -> bool {
        self.unit.is_linear() && Signature::of(&self.unit).is_zero() && self.unit.family == Family::None
    }

    pub fn base_value(&self) -> Option<f64> {
        let factor = positive(self.unit.to_base()).filter(|_| self.unit.is_linear())?;
        Some(self.value * factor).filter(|v| v.is_finite())
    }

    fn check(&self, other: &Quantity) -> Result<(), QuantityError> {
        finite(self.value)?;
        finite(other.value)?;
        if self.unit.is_linear() && other.unit.is_linear() {
            Ok(())
        } else {
            Err(QuantityError::Incompatible)
        }
    }

    /// A plain number takes the other side's unit; of two units the larger
    /// one is kept.
    pub fn add(&self, other: &Quantity, subtract: bool) -> Answer {
        self.check(other)?;
        let sign = if subtract { -1.0 } else { 1.0 };
        let (a, b) = (self.is_plain(), other.is_plain());
        if a && b {
            return Ok(Quantity::plain(finite(self.value + sign * other.value)?));
        }
        // `10 - 4 m` reads as `4 m` less ten.
        if a {
            return Ok(Quantity::new(finite(other.value + sign * self.value)?, other.unit.clone()));
        }
        if b {
            return Ok(Quantity::new(finite(self.value + sign * other.value)?, self.unit.clone()));
        }
        if Signature::of(&self.unit) != Signature::of(&other.unit) {
            return Err(QuantityError::Incompatible);
        }
        let base = |q: &Quantity| q.base_value().ok_or(QuantityError::NonFinite);
        let sum = finite(base(self)? + sign * base(other)?)?;
        let larger = if other.unit.to_base() > self.unit.to_base() { other } else { self };
        Ok(Quantity::new(finite(sum / larger.unit.to_base())?, larger.unit.clone()))
    }

    pub fn multiply(&self, other: &Quantity) -> Answer {
        self.combine(other, false)
    }

    fn combine(&self, other: &Quantity, divide: bool) -> Answer {
        self.check(other)?;
        let value = if divide { self.value / other.value } else { self.value * other.value };
        if self.is_plain() && !other.is_plain() {
            if !divide {
                return Ok(Quantity::new(finite(value)?, other.unit.clone()));
            }
            if other.value == 0.0 {
                return Err(QuantityError::DivisionByZero);
            }
            let value = finite(value)?;
            let per = factor(1.0 / other.unit.to_base())?;
            let none = Signature { base: Dims::ZERO, custom: vec![] };
            let inverse = none.combine(&Signature::of(&other.unit), true)?;
            let label = format!("1/{}", other.unit.label);
            return Ok(Quantity::new(value, Unit::linear(inverse.base, per, Family::None, label)));
        }
        if other.is_plain() && !self.is_plain() {
            return Ok(Quantity::new(finite(value)?, self.unit.clone()));
        }

        let (a, b) = (&self.unit, &other.unit);
        let signature = Signature::of(a).combine(&Signature::of(b), divide)?;
        let (fa, fb) = (factor(a.to_base())?, factor(b.to_base())?);
        let scale = factor(if divide { fa / fb } else { fa * fb })?;
        let value = finite(value)?;
        let family = if !divide && a.family == Family::None { b.family } else { a.family };
        let family = result_family(family, &signature);
        if signature.is_zero() && family == Family::None {
            return Ok(Quantity::plain(finite(value * scale)?));
        }
        let unit = |factor, label| Unit::linear(signature.base, factor, family, label);
        if !divide {
            let simple = !a.label.is_empty() && !a.label.contains(['/', '·', '²', '³', '(', ')']);
            if a.label == b.label && a.dims() == b.dims() && simple {
                return Ok(Quantity::new(value, unit(scale, format!("{}²", a.label))));
            }
            // `60 km/h × 2 h` leaves kilometres.
            for (rate, time) in [(a, b), (b, a)] {
                if let Some((above, _)) = split_rate(rate).filter(|(_, below)| measures(below, time.dims())) {
                    let unit = read_unit(&above)
                        .filter(|u| u.is_linear() && u.to_base() > 0.0)
                        .ok_or(QuantityError::Incompatible)?;
                    let family = if unit.dims() == signature.base { unit.family } else { family };
                    let value = finite(finite(value * scale)? / unit.to_base())?;
                    let unit = Unit::linear(signature.base, unit.to_base(), family, unit.label);
                    return Ok(Quantity::new(value, unit));
                }
            }
            for (square, edge) in [(a, b), (b, a)] {
                if square.label == format!("{}²", edge.label) && signature.custom.is_empty() {
                    let label = format!("{}³", edge.label);
                    return Ok(Quantity::new(value, unit(factor(square.to_base() * edge.to_base())?, label)));
                }
            }
            if family == Family::Energy {
                if let Some(hours) = watt_hours(a, b) {
                    return Ok(Quantity::new(value * scale / hours.to_base(), hours));
                }
            }
        }
        if let Some(known) = canonical(signature.base, family) {
            let known = Unit::from(known);
            let value = finite(value * scale / factor(known.to_base())?)?;
            return Ok(Quantity::new(value, known));
        }
        let label = format!("{}{}{}", bracket(&a.label), if divide { '/' } else { '·' }, bracket(&b.label));
        Ok(Quantity::new(value, unit(scale, label)))
    }

    pub fn divide(&self, other: &Quantity) -> Answer {
        if other.value == 0.0 {
            return Err(QuantityError::DivisionByZero);
        }
        self.check(other)?;
        if self.is_plain() || other.is_plain() {
            return self.combine(other, true);
        }
        let (a, b) = (&self.unit, &other.unit);
        let (sa, sb) = (Signature::of(a), Signature::of(b));
        if sa == sb {
            // `5 km / 1 m` is a rate per metre, `5 km / 2 m` a ratio.
            if other.value == 1.0 {
                let per = factor(a.to_base() / b.to_base())?;
                let label = format!("{}/{}", a.label, b.label);
                return Ok(Quantity::new(self.value, Unit::linear(sa.base, per, Family::None, label)));
            }
            let base = |q: &Quantity| q.base_value().ok_or(QuantityError::NonFinite);
            return Ok(Quantity::plain(finite(base(self)? / base(other)?)?));
        }
        let signature = sa.combine(&sb, true)?;
        let per = factor(a.to_base() / b.to_base())?;
        let value = finite(self.value / other.value)?;
        if let Some(unit) = cancelled(&signature, a, b) {
            return Ok(Quantity::new(finite(value * per / unit.to_base())?, unit));
        }
        let label = format!("{}/{}", bracket(&a.label), bracket(&b.label));
        Ok(Quantity::new(value, Unit::linear(signature.base, per, Family::None, label)))
    }

    pub fn power(&self, n: i32) -> Answer {
        if n != 2 && n != 3 {
            return Err(QuantityError::ExponentOverflow);
        }
        finite(self.value)?;
        if !self.unit.is_linear() {
            return Err(QuantityError::Incompatible);
        }
        let n = n as i8;
        let base = match self.unit.axis {
            Some(_) => Dims::ZERO,
            None => self.unit.dims().power(n).ok_or(QuantityError::ExponentOverflow)?,
        };
        let scale = factor(self.unit.to_base().powf(f64::from(n)))?;
        let value = finite(self.value.powf(f64::from(n)))?;
        if self.is_plain() {
            return Ok(Quantity::plain(value));
        }
        let label = catalog::power_label(&bracket(&self.unit.label), n);
        Ok(Quantity::new(value, Unit::linear(base, scale, self.unit.family, label)))
    }

    /// `to <unit>`. Composed units find their way to a named one: J/s to W,
    /// km divided by litres to mpg.
    pub fn converted(&self, target: &Unit, rates: &Rates) -> Answer {
        finite(self.value)?;
        let unit = &self.unit;
        let density = unit.family == Family::None && target.family == Family::Density;
        if unit.is_linear()
            && target.is_linear()
            && unit.dims() == target.dims()
            && (unit.family == target.family || density)
            && unit.to_base() > 0.0
            && target.to_base() > 0.0
        {
            let value = finite(self.value * unit.to_base() / target.to_base())?;
            return Ok(Quantity::new(value, target.clone()));
        }
        let through = |value: f64, from: &Unit| {
            convert_value(value, from, target, rates).map(|v| Quantity::new(v, target.clone()))
        };
        let direct = match canonical(unit.dims(), unit.family) {
            Some(known) => {
                let known = Unit::from(known);
                through(finite(self.value * unit.to_base() / known.to_base())?, &known)
            }
            None => through(self.value, unit),
        };
        if let Some(answer) = direct {
            return Ok(answer);
        }
        // Fuel economy typed as a division is an area (L/km) or its inverse.
        if !target.is_linear() {
            let anchored = |text: &str, value: f64| {
                let anchor = resolve_expression(text).filter(|u| !u.is_linear())?;
                through(positive(value)?, &anchor)
            };
            if unit.dims() == dims(2, 0, 0, 0, 0) && unit.label.contains('/') {
                if let Some(answer) = anchored("L/km", self.value * unit.to_base() / 1e-6) {
                    return Ok(answer);
                }
            }
            if unit.dims() == dims(-2, 0, 0, 0, 0) {
                let base = |text| resolve_expression(text).map(|u| u.to_base());
                if let (Some(km), Some(litre)) = (base("km"), base("L")) {
                    if let Some(answer) = anchored("km/L", self.value * unit.to_base() / (km / litre)) {
                        return Ok(answer);
                    }
                }
            }
        }
        Err(QuantityError::Incompatible)
    }
}

fn read_unit(label: &str) -> Option<Unit> {
    resolve_label(label).or_else(|| resolve_expression(label))
}

fn measures(label: &str, dims: Dims) -> bool {
    dims != Dims::ZERO && read_unit(label).is_some_and(|u| u.dims() == dims)
}

/// The two sides of `km/h`. A speed with a name of its own (`mph`) is split
/// through its alias.
fn split_rate(unit: &Unit) -> Option<(String, String)> {
    let mut label = unit.label.as_str();
    if !label.contains('/') && unit.dims() == SPEED {
        if let Some(catalog::Word::Known(def)) = catalog::resolve_word(label) {
            label = def.aliases.iter().find(|a| a.contains('/')).unwrap_or(&label);
        }
    }
    let (above, below) = label.split_once('/')?;
    (!above.is_empty() && !below.is_empty()).then(|| (above.into(), below.into()))
}

/// The catalog unit to show for these dimensions: the base unit if there is
/// one.
fn canonical(dims: Dims, family: Family) -> Option<&'static UnitDef> {
    let mut matching = catalog::all().iter().filter_map(|def| match def.kind {
        UnitKind::Factor(d, f) if d == dims && def.family == family => Some((def, f)),
        _ => None,
    });
    let first = matching.next()?;
    let base = std::iter::once(first).chain(matching).find(|(_, f)| *f == 1.0);
    Some(base.unwrap_or(first).0)
}

fn result_family(family: Family, signature: &Signature) -> Family {
    if signature.is_zero() {
        return if family == Family::Data { family } else { Family::None };
    }
    if !signature.custom.is_empty() {
        return family;
    }
    let only = |dims, family| if signature.base == dims { family } else { Family::None };
    match family {
        Family::None => only(ENERGY, Family::Energy),
        Family::Density => only(DENSITY, family),
        Family::Energy | Family::Torque => only(ENERGY, family),
        _ => family,
    }
}

/// `2 kW × 3 h` is 6 kWh, not joules.
fn watt_hours(a: &Unit, b: &Unit) -> Option<Unit> {
    [(a, b), (b, a)].into_iter().find_map(|(power, time)| {
        if power.dims() != POWER || time.label != "h" {
            return None;
        }
        match catalog::resolve_word(&format!("{}h", power.label))? {
            catalog::Word::Known(def) => Some(Unit::from(def)),
            catalog::Word::Derived(unit) => Some(unit),
        }
        .filter(|u| u.family == Family::Energy)
    })
}

/// The unit left when the two sides share a dimension: `100 km / 50 km/h`
/// is hours.
fn cancelled(signature: &Signature, a: &Unit, b: &Unit) -> Option<Unit> {
    if !signature.custom.is_empty() || signature.base == Dims::ZERO {
        return None;
    }
    let (x, y) = (a.dims(), b.dims());
    let shared = [(x.l, y.l), (x.m, y.m), (x.t, y.t), (x.a, y.a), (x.i, y.i)]
        .iter()
        .any(|(p, q)| *p != 0 && *q != 0);
    if !shared && (a.family == Family::None || a.family != b.family) {
        return None;
    }
    let family = if a.family == b.family { Family::None } else { result_family(a.family, signature) };
    let below = split_rate(b).and_then(|(_, below)| read_unit(&below));
    std::iter::once(b.clone())
        .chain(below)
        .find(|u| u.is_linear() && u.dims() == signature.base && u.family == family)
        .or_else(|| {
            canonical(signature.base, family).map(Unit::from).filter(|u| u.to_base() == 1.0)
        })
}
