//! The bundled offline public-holiday catalog.

use crate::temporal::timezone_catalog::LoadError;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

const HOLIDAYS: &str = include_str!("../../../../resources/NumlexHolidays/holidays.tsv");
const MANIFEST: &str = include_str!("../../../../resources/NumlexHolidays/sources.json");

pub struct HolidayCatalog {
    holidays: HashSet<String>,
    country_years: HashMap<String, HashSet<i32>>,
    /// The generated year coverage (closed range).
    pub year_range: (i32, i32),
    pub version: String,
    pub attribution: String,
    pub license: String,
    /// Sorted ISO country codes.
    pub countries: Vec<String>,
}

impl HolidayCatalog {
    pub fn shared() -> Option<&'static HolidayCatalog> {
        static SHARED: LazyLock<Option<HolidayCatalog>> =
            LazyLock::new(|| HolidayCatalog::load_checked(MANIFEST, HOLIDAYS).ok());
        SHARED.as_ref()
    }

    pub fn load_checked(manifest: &str, holidays: &str) -> Result<HolidayCatalog, LoadError> {
        let manifest: serde_json::Value =
            serde_json::from_str(manifest).map_err(|_| LoadError::MissingResource("sources.json".into()))?;
        let expected = manifest
            .get("resources")
            .and_then(|r| r.get("holidays.tsv"))
            .and_then(|m| m.get("sha256"))
            .and_then(|s| s.as_str())
            .ok_or_else(|| LoadError::IntegrityFailure("holidays.tsv".into()))?;
        let digest = Sha256::digest(holidays.as_bytes());
        let digest: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        if digest != expected {
            return Err(LoadError::IntegrityFailure("holidays.tsv".into()));
        }
        let version = manifest.get("version").and_then(|v| v.as_str()).unwrap_or("unknown").to_owned();
        let attribution =
            manifest.get("attribution").and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let license = manifest.get("license").and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let year_range = if let Some(range) = manifest.get("yearRange").and_then(|v| v.as_array()) {
            if range.len() == 2 {
                let lo = range[0].as_i64();
                let hi = range[1].as_i64();
                match (lo, hi) {
                    (Some(lo), Some(hi)) => (lo as i32, hi as i32),
                    _ => return Err(LoadError::IntegrityFailure("yearRange".into())),
                }
            } else {
                return Err(LoadError::IntegrityFailure("yearRange".into()));
            }
        } else if manifest
            .get("countries")
            .and_then(|v| v.as_object())
            .is_some_and(|o| !o.is_empty())
        {
            (0, 9999)
        } else {
            return Err(LoadError::IntegrityFailure("yearRange".into()));
        };

        let mut parsed: HashSet<String> = HashSet::new();
        let mut years: HashMap<String, HashSet<i32>> = HashMap::new();
        for raw_line in holidays.split('\n').filter(|l| !l.is_empty()) {
            if raw_line.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = raw_line.split('\t').collect();
            if fields.len() < 2 {
                continue;
            }
            let country = fields[0].to_uppercase();
            let parts: Vec<&str> = fields[1].split('-').collect();
            if parts.len() != 3 {
                continue;
            }
            let (Ok(year), Ok(month), Ok(day)) =
                (parts[0].parse::<i32>(), parts[1].parse::<i32>(), parts[2].parse::<i32>())
            else {
                continue;
            };
            parsed.insert(format!("{country}|{}-{month:02}-{day:02}", parts[0]));
            years.entry(country).or_default().insert(year);
        }
        if parsed.is_empty() {
            return Err(LoadError::IntegrityFailure("holidays.tsv".into()));
        }
        let mut countries: Vec<String> = years.keys().cloned().collect();
        countries.sort();
        Ok(HolidayCatalog {
            holidays: parsed,
            country_years: years,
            year_range,
            version,
            attribution,
            license,
            countries,
        })
    }

    /// A testable in-memory catalog (dates as ISO strings).
    pub fn from_entries(
        countries: HashMap<String, HashSet<String>>,
        year_range: (i32, i32),
        version: &str,
    ) -> HolidayCatalog {
        let mut parsed = HashSet::new();
        let mut years: HashMap<String, HashSet<i32>> = HashMap::new();
        for (country, dates) in countries {
            let cc = country.to_uppercase();
            for iso in dates {
                parsed.insert(format!("{cc}|{iso}"));
                if let Some(year) = iso.get(..4).and_then(|y| y.parse::<i32>().ok()) {
                    years.entry(cc.clone()).or_default().insert(year);
                }
            }
        }
        let mut list: Vec<String> = years.keys().cloned().collect();
        list.sort();
        HolidayCatalog {
            holidays: parsed,
            country_years: years,
            year_range,
            version: version.to_owned(),
            attribution: "test".into(),
            license: "test".into(),
            countries: list,
        }
    }

    pub fn is_supported(&self, country: &str) -> bool {
        self.country_years.contains_key(&country.to_uppercase())
    }

    pub fn supports(&self, country: &str, year: i32) -> bool {
        self.country_years
            .get(&country.to_uppercase())
            .is_some_and(|years| years.contains(&year))
    }

    pub fn is_holiday(&self, country: &str, year: i32, month: i32, day: i32) -> bool {
        let key = format!("{}|{year:04}-{month:02}-{day:02}", country.to_uppercase());
        self.holidays.contains(&key)
    }

    pub fn holiday_count(&self, country: &str) -> usize {
        let prefix = format!("{}|", country.to_uppercase());
        self.holidays.iter().filter(|h| h.starts_with(&prefix)).count()
    }
}
