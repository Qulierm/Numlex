//! Bundled national standard sales-tax presets (ported from Swift's
//! `TaxPresetCatalog.swift`). The catalog only seeds name/rate at
//! selection time; the engine never invents a rate.

use super::catalog::{verify_resource, LoadError};
use super::context::TaxPreset;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::LazyLock;

const DATA: &str = include_str!("../../../../resources/NumlexTax/tax-presets.json");
const MANIFEST: &str = include_str!("../../../../resources/NumlexTax/sources.json");
const RESOURCE: &str = "tax-presets.json";

static SHARED: LazyLock<Option<TaxPresetCatalog>> = LazyLock::new(TaxPresetCatalog::embedded);

#[derive(Debug, Clone, PartialEq)]
pub struct TaxPresetCatalog {
    pub version: String,
    pub snapshot_date: String,
    pub attribution: String,
    pub license: String,
    pub presets: Vec<TaxPreset>,
}

impl TaxPresetCatalog {
    pub fn shared() -> Option<&'static TaxPresetCatalog> {
        SHARED.as_ref()
    }

    pub fn embedded() -> Option<TaxPresetCatalog> {
        Self::from_resources(DATA.as_bytes(), MANIFEST).ok()
    }

    pub fn from_resources(data: &[u8], manifest: &str) -> Result<Self, LoadError> {
        let _manifest = verify_resource(data, manifest, RESOURCE)?;
        let root: Value =
            serde_json::from_slice(data).map_err(|_| LoadError::Malformed(RESOURCE.into()))?;
        let malformed = || LoadError::Malformed(RESOURCE.into());
        let object = root.as_object().ok_or_else(malformed)?;
        let string = |key: &str| {
            object
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(malformed)
        };
        let version = string("version")?;
        let snapshot_date = string("snapshotDate")?;
        let attribution = string("attribution")?;
        let license = string("license")?;
        let entries = object
            .get("presets")
            .and_then(Value::as_array)
            .ok_or_else(malformed)?;
        let mut presets = Vec::with_capacity(entries.len());
        for entry in entries {
            let preset = entry.as_object().ok_or_else(malformed)?;
            let field = |key: &str| {
                preset
                    .get(key)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(malformed)
            };
            let rate_percent = match preset.get("ratePercent") {
                None | Some(Value::Null) => None,
                Some(value) => Some(value.as_f64().ok_or_else(malformed)?),
            };
            presets.push(TaxPreset {
                region: field("region")?.to_uppercase(),
                name: field("name")?,
                rate_percent,
                note: field("note")?,
                source_title: field("sourceTitle")?,
                source_url: field("sourceURL")?,
            });
        }
        if presets.is_empty() {
            return Err(LoadError::Malformed("presets".into()));
        }
        let mut seen = HashSet::new();
        for preset in &presets {
            if !seen.insert(preset.region.clone()) {
                return Err(LoadError::Malformed(format!("duplicate region {}", preset.region)));
            }
            if let Some(rate) = preset.rate_percent {
                if !rate.is_finite() || !(0.0..100.0).contains(&rate) {
                    return Err(LoadError::Malformed(format!("rate {}", preset.region)));
                }
            }
            if preset.source_title.is_empty() || !preset.source_url.starts_with("https://") {
                return Err(LoadError::Malformed(format!("provenance {}", preset.region)));
            }
        }
        Ok(TaxPresetCatalog { version, snapshot_date, attribution, license, presets })
    }

    /// A testable in-memory catalog.
    pub fn new(
        version: impl Into<String>,
        snapshot_date: impl Into<String>,
        attribution: impl Into<String>,
        license: impl Into<String>,
        presets: Vec<TaxPreset>,
    ) -> Self {
        TaxPresetCatalog {
            version: version.into(),
            snapshot_date: snapshot_date.into(),
            attribution: attribution.into(),
            license: license.into(),
            presets,
        }
    }

    pub fn preset(&self, region: &str) -> Option<&TaxPreset> {
        let key = region.trim().to_uppercase();
        if key.is_empty() {
            return None;
        }
        self.presets.iter().find(|preset| preset.region == key)
    }
}

/// The thin API over the bundled resource catalog, like Swift's
/// `TaxPresets`. A missing resource yields an empty preset list.
pub struct TaxPresets;

impl TaxPresets {
    pub fn catalog() -> Option<&'static TaxPresetCatalog> {
        TaxPresetCatalog::shared()
    }

    pub fn version() -> &'static str {
        Self::catalog().map_or("unavailable", |catalog| catalog.version.as_str())
    }

    pub fn all() -> &'static [TaxPreset] {
        Self::catalog().map_or(&[], |catalog| catalog.presets.as_slice())
    }

    pub fn preset(for_region: &str) -> Option<&'static TaxPreset> {
        Self::catalog()?.preset(for_region)
    }
}
