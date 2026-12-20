//! Exchange rates, as published: units of each currency per one unit of base.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct Rates {
    pub base: String,
    pub rates: HashMap<String, f64>,
}

impl Default for Rates {
    fn default() -> Self {
        Rates { base: "USD".into(), rates: HashMap::new() }
    }
}

impl Rates {
    /// Units of `to` per one `from`.
    pub fn rate(&self, from: &str, to: &str) -> Option<f64> {
        if from == to {
            return Some(1.0);
        }
        let usable = |code: &str| self.rates.get(code).copied().filter(|r| r.is_finite() && *r > 0.0);
        Some(usable(to)? / usable(from)?)
    }
}
