//! Measurement units: definitions, lookup, quantity algebra, conversion.

pub mod catalog;
mod context;
mod currencies;
pub mod custom;
mod data;
mod quantity;
mod target;

pub use catalog::{resolve_expression, resolve_label};
pub use context::{CustomUnit, UnitContext};
pub use currencies::CODES as CURRENCY_CODES;
pub use quantity::{Presentation, Quantity, QuantityError};
pub use target::resolve_target;

/// Exponents of length, mass, time, temperature and current.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Dims {
    pub l: i8,
    pub m: i8,
    pub t: i8,
    pub a: i8,
    pub i: i8,
}

pub const fn dims(l: i8, m: i8, t: i8, a: i8, i: i8) -> Dims {
    Dims { l, m, t, a, i }
}

impl Dims {
    pub const ZERO: Dims = dims(0, 0, 0, 0, 0);

    pub fn combine(self, other: Dims, op: impl Fn(i8, i8) -> Option<i8>) -> Option<Dims> {
        Some(dims(
            op(self.l, other.l)?,
            op(self.m, other.m)?,
            op(self.t, other.t)?,
            op(self.a, other.a)?,
            op(self.i, other.i)?,
        ))
    }

    pub fn plus(self, other: Dims) -> Option<Dims> {
        self.combine(other, i8::checked_add)
    }

    pub fn minus(self, other: Dims) -> Option<Dims> {
        self.combine(other, i8::checked_sub)
    }

    pub fn power(self, n: i8) -> Option<Dims> {
        self.combine(dims(n, n, n, n, n), i8::checked_mul)
    }
}

/// Keeps quantities apart that share dimensions: energy and torque, Bq and
/// Hz, angles and plain numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Family {
    None,
    Angle,
    Data,
    Energy,
    Torque,
    Activity,
    AbsorbedDose,
    DoseEquivalent,
    LuminousIntensity,
    LuminousFlux,
    Fuel,
    Pixels,
    Density,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Temperature {
    Celsius,
    Fahrenheit,
    Kelvin,
    Rankine,
}

impl Temperature {
    pub fn to_kelvin(self, v: f64) -> f64 {
        match self {
            Temperature::Celsius => v + 273.15,
            Temperature::Fahrenheit => (v - 32.0) * 5.0 / 9.0 + 273.15,
            Temperature::Kelvin => v,
            Temperature::Rankine => v * 5.0 / 9.0,
        }
    }

    pub fn from_kelvin(self, k: f64) -> f64 {
        match self {
            Temperature::Celsius => k - 273.15,
            Temperature::Fahrenheit => (k - 273.15) * 9.0 / 5.0 + 32.0,
            Temperature::Kelvin => k,
            Temperature::Rankine => k * 9.0 / 5.0,
        }
    }
}

/// How a unit converts. Only `Factor` takes part in algebra.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UnitKind {
    Factor(Dims, f64),
    Temperature(Temperature),
    Currency(&'static str),
    /// Litres per metre per unit. Economy forms (km/L) are reciprocal.
    Fuel { factor: f64, reciprocal: bool },
}

#[derive(Debug)]
pub struct UnitDef {
    pub id: &'static str,
    pub kind: UnitKind,
    pub label: &'static str,
    pub family: Family,
    /// Case matters: `MB` is bytes, `Mb` is bits.
    pub aliases: &'static [&'static str],
    /// SI prefixes the unit takes.
    pub prefixes: &'static [&'static str],
}

const fn unit(
    id: &'static str,
    kind: UnitKind,
    label: &'static str,
    family: Family,
    aliases: &'static [&'static str],
    prefixes: &'static [&'static str],
) -> UnitDef {
    UnitDef { id, kind, label, family, aliases, prefixes }
}

/// A resolved unit or unit expression.
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    pub kind: UnitKind,
    pub family: Family,
    /// Shown next to answers: `km/h`.
    pub label: String,
    /// The expression as resolved: `m^2` typed out keeps that name while its
    /// label is `m²`.
    pub name: String,
    /// The independent dimension of a custom `new unit`.
    pub axis: Option<usize>,
}

impl Unit {
    pub fn linear(dims: Dims, factor: f64, family: Family, label: String) -> Unit {
        Unit { kind: UnitKind::Factor(dims, factor), family, name: label.clone(), label, axis: None }
    }

    pub fn is_linear(&self) -> bool {
        matches!(self.kind, UnitKind::Factor(..))
    }

    pub fn dims(&self) -> Dims {
        match self.kind {
            UnitKind::Factor(dims, _) => dims,
            _ => Dims::ZERO,
        }
    }

    /// Base units per one; 1 for units that do not convert by a factor.
    pub fn to_base(&self) -> f64 {
        match self.kind {
            UnitKind::Factor(_, factor) => factor,
            _ => 1.0,
        }
    }

    /// The same unit, whatever it is called.
    pub fn same_as(&self, other: &Unit) -> bool {
        self.kind == other.kind && self.family == other.family
    }

    /// Whether both measure the same thing and convert without a rate table.
    pub fn same_quantity(&self, other: &Unit) -> bool {
        use UnitKind::*;
        match (self.kind, other.kind) {
            (Temperature(_), Temperature(_)) | (Currency(_), Currency(_)) => true,
            (Fuel { reciprocal: a, .. }, Fuel { reciprocal: b, .. }) => a == b,
            (Factor(a, _), Factor(b, _)) => a == b && self.family == other.family,
            _ => false,
        }
    }
}

impl From<&UnitDef> for Unit {
    fn from(def: &UnitDef) -> Unit {
        Unit {
            kind: def.kind,
            family: def.family,
            label: def.label.into(),
            name: def.label.into(),
            axis: None,
        }
    }
}
