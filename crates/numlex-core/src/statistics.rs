//! Statistics shared by the function registry, the phrase lane and the footer.

/// The largest magnitude a random bound may have (exact as `f64`).
pub const MAX_RANDOM_MAGNITUDE: f64 = 9_007_199_254_740_992.0;

/// Overflow-safe midpoint: `(-1e308, 1e308)` is 0, not infinity.
pub fn midpoint(a: f64, b: f64) -> f64 {
    let diff = b - a;
    if diff.is_finite() { a + diff / 2.0 } else { a / 2.0 + b / 2.0 }
}

pub fn median(values: &[f64]) -> Option<f64> {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    match n {
        0 => None,
        _ if n % 2 == 1 => Some(sorted[n / 2]),
        _ => Some(midpoint(sorted[n / 2 - 1], sorted[n / 2])),
    }
}

/// The finite mean. A plain sum can overflow while the mean is finite
/// (`average(1e308, 1e308)`), so shift by the largest value, then by the
/// smallest, before giving up.
pub fn average(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let n = values.len() as f64;
    let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
    let mean = if let Some(sum) = kahan_sum(values.iter().copied()) {
        sum / n
    } else if let Some(shifted) = kahan_sum(values.iter().map(|v| hi - v)) {
        hi - shifted / n
    } else {
        lo + kahan_sum(values.iter().map(|v| v - lo))? / n
    };
    mean.is_finite().then_some(mean)
}

/// Compensated sum, or `None` as soon as it stops being finite.
fn kahan_sum(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (mut sum, mut comp) = (0.0f64, 0.0f64);
    for v in values {
        let y = v - comp;
        let t = sum + y;
        comp = (t - sum) - y;
        sum = t;
        if !sum.is_finite() {
            return None;
        }
    }
    Some(sum)
}

/// Sample standard deviation (n - 1). Deviations are scaled by the largest
/// one so squaring cannot overflow while the result is finite.
pub fn stdev(values: &[f64]) -> Option<f64> {
    if values.len() < 2 {
        return None;
    }
    let mean = average(values)?;
    let mut scale = 0.0f64;
    for x in values {
        let delta = (x - mean).abs();
        if !delta.is_finite() {
            return None;
        }
        scale = scale.max(delta);
    }
    if scale == 0.0 {
        return Some(0.0);
    }
    let ssq: f64 = values.iter().map(|x| ((x - mean) / scale).powi(2)).sum();
    let sd = scale * (ssq / (values.len() - 1) as f64).sqrt();
    sd.is_finite().then_some(sd)
}

/// Integer bounds inside ±2^53 with `low <= high`.
pub fn rand_bounds(low: f64, high: f64) -> Option<(i64, i64)> {
    let ok = |x: f64| x.is_finite() && x == x.round() && x.abs() <= MAX_RANDOM_MAGNITUDE;
    (ok(low) && ok(high) && low <= high).then_some((low as i64, high as i64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_extreme_values() {
        assert_eq!(midpoint(-1e308, 1e308), 0.0);
        assert_eq!(average(&[1e308, 1e308]), Some(1e308));
        assert_eq!(median(&[3.0, 1.0, 2.0, 4.0]), Some(2.5));
        assert_eq!(stdev(&[5.0, 5.0]), Some(0.0));
        assert!((stdev(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]).unwrap() - 2.138089935).abs() < 1e-9);
        assert!(stdev(&[1e308, 0.9e308]).unwrap().is_finite());
    }

    #[test]
    fn validates_random_bounds() {
        assert_eq!(rand_bounds(1.0, 6.0), Some((1, 6)));
        assert_eq!(rand_bounds(6.0, 1.0), None);
        assert_eq!(rand_bounds(1.5, 6.0), None);
        assert_eq!(rand_bounds(0.0, 1e17), None);
    }
}
