//! Exchange rates, cached for use offline. The window downloads them, because
//! a web view knows the proxy settings of the system.

use crate::store::replace;
use numlex_core::rates::Rates;
use numlex_core::units::CURRENCY_CODES;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const FILE: &str = "rates.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    base: String,
    rates: HashMap<String, f64>,
    /// Seconds since 1970.
    pub fetched_at: u64,
}

/// What open.er-api.com answers.
#[derive(Debug, Deserialize)]
pub struct Document {
    result: String,
    base_code: String,
    rates: HashMap<String, f64>,
}

impl Snapshot {
    /// Only known currencies with usable rates, and only with their base.
    fn new(base: String, mut rates: HashMap<String, f64>, fetched_at: u64) -> Option<Snapshot> {
        rates.retain(|code, rate| {
            CURRENCY_CODES.contains(&code.as_str()) && rate.is_finite() && *rate > 0.0
        });
        *rates.get_mut(&base)? = 1.0;
        (rates.len() > 1).then_some(Snapshot { base, rates, fetched_at })
    }

    pub fn load(directory: &Path) -> Option<Snapshot> {
        let data = std::fs::read(directory.join(FILE)).ok()?;
        let Snapshot { base, rates, fetched_at } = serde_json::from_slice(&data).ok()?;
        Snapshot::new(base, rates, fetched_at)
    }

    pub fn received(document: Document) -> Option<Snapshot> {
        let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
        let is_success = document.result == "success";
        Snapshot::new(document.base_code, document.rates, seconds).filter(|_| is_success)
    }

    pub fn save(&self, directory: &Path) {
        // Rates are fetched again next time, so a failure costs nothing.
        if let Ok(data) = serde_json::to_vec(self) {
            let _ = replace(directory, FILE, &data);
        }
    }

    pub fn table(&self) -> Rates {
        Rates { base: self.base.clone(), rates: self.rates.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unusable_rates_are_left_out() {
        let table = |pairs: &[(&str, f64)]| pairs.iter().map(|(c, r)| (c.to_string(), *r)).collect();
        let rates = table(&[("USD", 2.0), ("EUR", 0.9), ("GBP", -1.0), ("XXZ", 3.0)]);
        let snapshot = Snapshot::new("USD".into(), rates, 0).unwrap();
        assert_eq!(snapshot.rates, table(&[("USD", 1.0), ("EUR", 0.9)]));
        assert!(Snapshot::new("USD".into(), table(&[("EUR", 0.9)]), 0).is_none());
        assert!(Snapshot::new("USD".into(), table(&[("USD", 1.0)]), 0).is_none());
    }
}
