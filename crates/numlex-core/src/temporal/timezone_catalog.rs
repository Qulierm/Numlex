//! The bundled offline timezone catalog.

use crate::temporal::context::Zone;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

const IANA_ZONES: &str = include_str!("../../../../resources/NumlexTimezones/iana-zones.tsv");
const CITIES: &str = include_str!("../../../../resources/NumlexTimezones/cities.tsv");
const COUNTRIES: &str = include_str!("../../../../resources/NumlexTimezones/countries.tsv");
const COUNTRY_NAMES: &str = include_str!("../../../../resources/NumlexTimezones/country-names.tsv");
const AIRPORTS: &str = include_str!("../../../../resources/NumlexTimezones/airports.tsv");
const MANIFEST: &str = include_str!("../../../../resources/NumlexTimezones/sources.json");

#[derive(Debug, Clone, PartialEq)]
pub struct City {
    pub name: String,
    pub ascii_name: String,
    pub country: String,
    pub population: i64,
    pub zone: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CityLookup {
    Zone(String),
    Ambiguous(Vec<City>),
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    MissingResource(String),
    IntegrityFailure(String),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::MissingResource(name) => write!(f, "missing resource {name}"),
            LoadError::IntegrityFailure(name) => write!(f, "integrity failure {name}"),
        }
    }
}

impl std::error::Error for LoadError {}

pub struct TimezoneCatalog {
    pub iana_version: String,
    pub zones: Vec<String>,
    pub aliases: HashMap<String, String>,
    pub cities: Vec<City>,
    pub countries: HashMap<String, String>,
    pub country_names: HashMap<String, String>,
    pub airports: HashMap<String, String>,
    city_index: HashMap<String, Vec<usize>>,
    zone_set: HashSet<String>,
    folded_zones: HashMap<String, String>,
    folded_aliases: HashMap<String, String>,
}

impl TimezoneCatalog {
    pub fn shared() -> Option<&'static TimezoneCatalog> {
        static SHARED: LazyLock<Option<TimezoneCatalog>> = LazyLock::new(|| {
            TimezoneCatalog::load_checked(
                MANIFEST, IANA_ZONES, CITIES, COUNTRIES, COUNTRY_NAMES, AIRPORTS,
            )
            .ok()
        });
        SHARED.as_ref()
    }

    /// Testable loader: verifies the manifest hashes and parses the files.
    pub fn load_checked(
        manifest: &str,
        iana_zones: &str,
        cities: &str,
        countries: &str,
        country_names: &str,
        airports: &str,
    ) -> Result<TimezoneCatalog, LoadError> {
        let manifest: serde_json::Value =
            serde_json::from_str(manifest).map_err(|_| LoadError::IntegrityFailure("sources.json".into()))?;
        let recorded = manifest
            .get("resources")
            .and_then(|r| r.as_object())
            .ok_or_else(|| LoadError::IntegrityFailure("sources.json".into()))?;
        let files: [(&str, &str); 5] = [
            ("iana-zones.tsv", iana_zones),
            ("cities.tsv", cities),
            ("countries.tsv", countries),
            ("country-names.tsv", country_names),
            ("airports.tsv", airports),
        ];
        for (name, text) in files {
            let expected = recorded
                .get(name)
                .and_then(|meta| meta.get("sha256"))
                .and_then(|sha| sha.as_str())
                .ok_or_else(|| LoadError::IntegrityFailure(name.to_owned()))?;
            let digest = sha256_hex(text.as_bytes());
            if digest != expected {
                return Err(LoadError::IntegrityFailure(name.to_owned()));
            }
        }
        TimezoneCatalog::parse(manifest, iana_zones, cities, countries, country_names, airports)
    }

    fn parse(
        manifest: serde_json::Value,
        iana_zones: &str,
        cities_text: &str,
        countries_text: &str,
        country_names_text: &str,
        airports_text: &str,
    ) -> Result<TimezoneCatalog, LoadError> {
        let iana_version = manifest
            .get("ianaVersion")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_owned();
        let lines = |text: &str| -> Vec<String> {
            text.split('\n')
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let mut zones: Vec<String> = Vec::new();
        let mut aliases: HashMap<String, String> = HashMap::new();
        for line in lines(iana_zones) {
            let fields: Vec<&str> = line.split('\t').collect();
            let Some(zone) = fields.first().filter(|z| !z.is_empty()) else { continue };
            zones.push((*zone).to_owned());
            if fields.len() > 2 {
                for alias in fields[2].split(',') {
                    aliases.insert(alias.to_owned(), (*zone).to_owned());
                }
            }
        }
        let zone_set: HashSet<String> = zones.iter().cloned().collect();
        let mut folded_zones: HashMap<String, String> = HashMap::new();
        for zone in &zones {
            folded_zones.entry(zone.to_lowercase()).or_insert_with(|| zone.clone());
        }
        let mut sorted_aliases: Vec<(&String, &String)> = aliases.iter().collect();
        sorted_aliases.sort_by(|a, b| a.0.cmp(b.0));
        let mut folded_aliases: HashMap<String, String> = HashMap::new();
        for (key, value) in sorted_aliases {
            folded_aliases.entry(key.to_lowercase()).or_insert_with(|| value.clone());
        }

        let mut cities: Vec<City> = Vec::new();
        for line in lines(cities_text) {
            let fields: Vec<&str> = line.split('\t').collect();
            if fields.len() < 5 {
                continue;
            }
            let Ok(population) = fields[3].parse::<i64>() else { continue };
            cities.push(City {
                name: fields[0].to_owned(),
                ascii_name: fields[1].to_owned(),
                country: fields[2].to_owned(),
                population,
                zone: fields[4].to_owned(),
            });
        }
        let mut city_index: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, city) in cities.iter().enumerate() {
            let key = normalized_name(&city.name);
            city_index.entry(key.clone()).or_default().push(i);
            if city.ascii_name != city.name {
                let ascii_key = normalized_name(&city.ascii_name);
                if ascii_key != key {
                    city_index.entry(ascii_key).or_default().push(i);
                }
            }
        }

        let mut country_names: HashMap<String, String> = HashMap::new();
        for line in lines(country_names_text) {
            let fields: Vec<&str> = line.split('\t').collect();
            if fields.len() < 4 {
                continue;
            }
            let key = normalized_name(fields[1]);
            if !key.is_empty() {
                country_names.insert(key, fields[0].to_uppercase());
            }
        }

        let mut countries: HashMap<String, String> = HashMap::new();
        for line in lines(countries_text) {
            let fields: Vec<&str> = line.split('\t').filter(|f| !f.is_empty()).collect();
            if fields.len() < 2 {
                continue;
            }
            countries.insert(fields[0].to_uppercase(), fields[1].to_owned());
        }

        let mut airports: HashMap<String, String> = HashMap::new();
        for line in lines(airports_text) {
            let fields: Vec<&str> = line.split('\t').collect();
            if fields.len() < 3 {
                continue;
            }
            let zone = fields[2].to_owned();
            let iata = fields[0].to_uppercase();
            let icao = fields[1].to_uppercase();
            if !iata.is_empty() {
                airports.insert(iata, zone.clone());
            }
            if !icao.is_empty() {
                airports.insert(icao, zone);
            }
        }

        Ok(TimezoneCatalog {
            iana_version,
            zones,
            aliases,
            cities,
            countries,
            country_names,
            airports,
            city_index,
            zone_set,
            folded_zones,
            folded_aliases,
        })
    }

    /// A city zone with the documented strict-largest-population policy.
    pub fn zone_for_city(&self, raw: &str) -> CityLookup {
        let text = raw.trim();
        let (name, qualifier) = match text.rfind(',') {
            Some(comma) => {
                let qualifier =
                    text[comma + 1..].trim().to_uppercase();
                (&text[..comma], Some(qualifier))
            }
            None => (text, None),
        };
        let key = normalized_name(name);
        if key.is_empty() {
            return CityLookup::Unknown;
        }
        let matches: Vec<&City> = self
            .city_index
            .get(&key)
            .map(|indices| indices.iter().map(|&i| &self.cities[i]).collect())
            .unwrap_or_default();
        let candidates: Vec<City> = match qualifier {
            Some(q) => matches.into_iter().filter(|c| c.country == q).cloned().collect(),
            None => matches.into_iter().cloned().collect(),
        };
        resolve_cities(candidates)
    }

    pub fn zone_for_country_name(&self, name: &str) -> Option<String> {
        let key = normalized_name(name);
        let code = self.country_names.get(&key)?;
        self.zone_for_country(code)
    }

    pub fn zone_for_country(&self, code: &str) -> Option<String> {
        self.countries.get(&code.trim().to_uppercase()).cloned()
    }

    pub fn zone_for_airport_code(&self, code: &str) -> Option<String> {
        self.airports.get(&code.trim().to_uppercase()).cloned()
    }

    /// Canonicalizes an IANA identifier (alias or canonical), ignoring case.
    pub fn canonical_zone(&self, raw: &str) -> Option<String> {
        let text = raw.trim();
        if self.zone_set.contains(text) {
            return Some(text.to_owned());
        }
        if let Some(target) = self.aliases.get(text) {
            return Some(target.clone());
        }
        let folded = text.to_lowercase();
        self.folded_zones
            .get(&folded)
            .or_else(|| self.folded_aliases.get(&folded))
            .cloned()
    }

    /// True only when the identifier is canonical AND the zone database
    /// can build it.
    pub fn is_available(&self, identifier: &str) -> bool {
        let Some(zone) = self.canonical_zone(identifier) else { return false };
        Zone::from_identifier(&zone).is_some()
    }

    pub fn alias_count(&self) -> usize {
        self.aliases.len()
    }
}

pub fn resolve_cities(mut candidates: Vec<City>) -> CityLookup {
    candidates.sort_by(|a, b| {
        b.population
            .cmp(&a.population)
            .then_with(|| (a.country.as_str(), a.zone.as_str()).cmp(&(b.country.as_str(), b.zone.as_str())))
    });
    let Some(best) = candidates.first() else { return CityLookup::Unknown };
    if candidates.len() > 1 && candidates[1].population == best.population {
        return CityLookup::Ambiguous(candidates);
    }
    CityLookup::Zone(best.zone.clone())
}

/// Safe name key: lowercased, diacritics folded, punctuation removed,
/// whitespace collapsed.
pub fn normalized_name(raw: &str) -> String {
    let folded: String = raw
        .nfd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase();
    let mut out = String::new();
    let mut last_space = false;
    for c in folded.chars() {
        if c.is_alphanumeric() {
            out.push(c);
            last_space = false;
        } else if !last_space && !out.is_empty() {
            out.push(' ');
            last_space = true;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}
