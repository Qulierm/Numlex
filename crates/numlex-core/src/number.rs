//! Semantic number kinds and reduced rationals.

/// What a numeric value means. The raw value is always canonical: a percent
/// stores its ratio (`40%` is 0.4) and a multiplier its factor. The kind
/// drives display and contextual percentages, never the arithmetic value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NumericKind {
    #[default]
    Plain,
    Percent,
    Fraction,
    Multiplier,
    /// A natural compound duration (`1 h 30 min`).
    Duration,
    /// An explicit `as timespan` duration.
    Timespan,
    /// Seconds produced by the timecode lane; excluded from totals.
    TimecodeSeconds,
}

/// A reduced fraction: positive denominator, sign on the numerator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rational {
    pub numerator: i64,
    pub denominator: i64,
}

impl Rational {
    pub const ZERO: Rational = Rational { numerator: 0, denominator: 1 };
    pub const MAX_DENOMINATOR: i64 = 1_000_000;
    pub const TOLERANCE: f64 = 1e-9;

    pub fn value(self) -> f64 {
        self.numerator as f64 / self.denominator as f64
    }

    /// `None` for a zero denominator or when a sign flip would overflow.
    pub fn reduce(numerator: i64, denominator: i64) -> Option<Rational> {
        if denominator == 0 || numerator == i64::MIN || denominator == i64::MIN {
            return None;
        }
        let (num, den) = if denominator < 0 {
            (-numerator, -denominator)
        } else {
            (numerator, denominator)
        };
        let g = gcd(num.abs(), den);
        Some(Rational { numerator: num / g, denominator: den / g })
    }

    pub fn from_f64(value: f64) -> Option<Rational> {
        Self::approximate(value, Self::MAX_DENOMINATOR, Self::TOLERANCE)
    }

    /// The first continued-fraction convergent within the relative
    /// tolerance whose denominator stays inside the bound.
    pub fn approximate(value: f64, max_denominator: i64, tolerance: f64) -> Option<Rational> {
        if !value.is_finite() {
            return None;
        }
        if value == 0.0 {
            return Some(Self::ZERO);
        }
        let sign: i64 = if value < 0.0 { -1 } else { 1 };
        let v = value.abs();
        if v.round() == v && v < 9.223_372_036_854_776e18 {
            return Some(Rational { numerator: sign * v as i64, denominator: 1 });
        }
        let close = |p: i64, q: i64| (p as f64 / q as f64 - v).abs() <= tolerance * v.max(1.0);

        let mut a0 = v;
        let (mut p0, mut q0, mut p1, mut q1) = (0i64, 1i64, 1i64, 0i64);
        for _ in 0..200 {
            if q1 > max_denominator || !(0.0..4_611_686_018_427_387_904.0).contains(&a0) {
                break;
            }
            let a = a0 as i64;
            let next = |x1: i64, x0: i64| a.checked_mul(x1).and_then(|x| x.checked_add(x0));
            let (Some(p2), Some(q2)) = (next(p1, p0), next(q1, q0)) else { break };
            if p2 >= 1 << 62 || q2 > max_denominator || q2 == 0 {
                break;
            }
            (p0, q0, p1, q1) = (p1, q1, p2, q2);
            if close(p1, q1) {
                return Some(Rational { numerator: sign * p1, denominator: q1 });
            }
            let frac = a0 - a as f64;
            if frac < 1e-15 {
                break;
            }
            a0 = 1.0 / frac;
        }
        None
    }
}

fn gcd(mut a: i64, mut b: i64) -> i64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(numerator: i64, denominator: i64) -> Option<Rational> {
        Some(Rational { numerator, denominator })
    }

    #[test]
    fn reduces_to_canonical_form() {
        assert_eq!(Rational::reduce(2, 10), r(1, 5));
        assert_eq!(Rational::reduce(3, -6), r(-1, 2));
        assert_eq!(Rational::reduce(0, 7), r(0, 1));
        assert_eq!(Rational::reduce(1, 0), None);
        assert_eq!(Rational::reduce(i64::MIN, -1), None);
        assert_eq!(Rational::reduce(1, i64::MIN), None);
    }

    #[test]
    fn approximates_doubles() {
        assert_eq!(Rational::from_f64(0.2), r(1, 5));
        assert_eq!(Rational::from_f64(-0.75), r(-3, 4));
        assert_eq!(Rational::from_f64(1.0 / 3.0), r(1, 3));
        assert_eq!(Rational::from_f64(4.0), r(4, 1));
        assert_eq!(Rational::from_f64(f64::NAN), None);
        assert_eq!(Rational::from_f64(1e-300), r(0, 1));
    }
}
