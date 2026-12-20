//! Estimated national income-tax tables (ported from Swift's
//! `IncomeTaxCatalog.swift`). The bundled `income-tax.json` is verified
//! against the SHA-256 recorded in its `sources.json`.

use super::catalog::{verify_resource, LoadError};
use serde_json::Value;
use std::sync::LazyLock;

const DATA: &str = include_str!("../../../../resources/NumlexIncomeTax/income-tax.json");
const MANIFEST: &str = include_str!("../../../../resources/NumlexIncomeTax/sources.json");
const RESOURCE: &str = "income-tax.json";

static SHARED: LazyLock<Option<IncomeTaxCatalog>> = LazyLock::new(IncomeTaxCatalog::embedded);

#[derive(Debug, Clone, PartialEq)]
pub struct Bracket {
    /// The inclusive upper bound of the slice; `None` is open-ended.
    pub up_to: Option<f64>,
    /// The marginal rate as a fraction (`0.22` = 22%).
    pub rate: f64,
}

impl Bracket {
    pub fn new(up_to: Option<f64>, rate: f64) -> Self {
        Bracket { up_to, rate }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct IncomeTaxTable {
    pub country: String,
    pub aliases: Vec<String>,
    pub currency: String,
    pub tax_year: i32,
    pub tax_period: String,
    pub brackets: Vec<Bracket>,
    pub source_title: String,
    pub source_url: String,
    pub note: String,
}

impl IncomeTaxTable {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        country: impl Into<String>,
        aliases: Vec<String>,
        currency: impl Into<String>,
        tax_year: i32,
        tax_period: impl Into<String>,
        brackets: Vec<Bracket>,
        source_title: impl Into<String>,
        source_url: impl Into<String>,
        note: impl Into<String>,
    ) -> Self {
        IncomeTaxTable {
            country: country.into(),
            aliases,
            currency: currency.into(),
            tax_year,
            tax_period: tax_period.into(),
            brackets,
            source_title: source_title.into(),
            source_url: source_url.into(),
            note: note.into(),
        }
    }

    /// Pure progressive calculation: every bracket taxes its own slice of
    /// the taxable amount. Deterministic, no rounding.
    pub fn tax(&self, income: f64) -> f64 {
        if !income.is_finite() || income <= 0.0 {
            return 0.0;
        }
        let mut lower = 0.0;
        let mut tax = 0.0;
        for bracket in &self.brackets {
            let upper = bracket.up_to.unwrap_or(f64::INFINITY);
            if !(upper > lower) {
                continue;
            }
            let slice = income.min(upper) - lower;
            if slice > 0.0 {
                tax += slice * bracket.rate;
            }
            lower = upper;
            if income <= upper {
                break;
            }
        }
        if tax.is_finite() { tax } else { 0.0 }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct IncomeTaxCatalog {
    pub version: String,
    pub snapshot_date: String,
    pub model: String,
    pub tables: Vec<IncomeTaxTable>,
}

impl IncomeTaxCatalog {
    pub fn shared() -> Option<&'static IncomeTaxCatalog> {
        SHARED.as_ref()
    }

    pub fn embedded() -> Option<IncomeTaxCatalog> {
        Self::from_resources(DATA.as_bytes(), MANIFEST).ok()
    }

    /// Load and verify a catalog from its data and manifest bytes.
    pub fn from_resources(data: &[u8], manifest: &str) -> Result<Self, LoadError> {
        let _manifest = verify_resource(data, manifest, RESOURCE)?;
        let root: Value =
            serde_json::from_slice(data).map_err(|_| LoadError::Malformed(RESOURCE.into()))?;
        let malformed = || LoadError::Malformed(RESOURCE.into());
        let object = root.as_object().ok_or_else(malformed)?;
        let field = |key: &str| {
            object
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(malformed)
        };
        let version = field("version")?;
        let snapshot_date = field("snapshotDate")?;
        let model = field("model")?;
        let countries = object
            .get("countries")
            .and_then(Value::as_array)
            .ok_or_else(malformed)?;
        let mut tables = Vec::with_capacity(countries.len());
        for entry in countries {
            tables.push(parse_table(entry)?);
        }
        if tables.is_empty() {
            return Err(LoadError::Malformed("countries".into()));
        }
        Ok(IncomeTaxCatalog { version, snapshot_date, model, tables })
    }

    /// A testable in-memory catalog.
    pub fn new(
        version: impl Into<String>,
        snapshot_date: impl Into<String>,
        model: impl Into<String>,
        tables: Vec<IncomeTaxTable>,
    ) -> Self {
        IncomeTaxCatalog {
            version: version.into(),
            snapshot_date: snapshot_date.into(),
            model: model.into(),
            tables,
        }
    }

    /// Case-insensitive country/alias lookup.
    pub fn table(&self, country: &str) -> Option<&IncomeTaxTable> {
        let key = country.trim().to_lowercase();
        if key.is_empty() {
            return None;
        }
        for table in &self.tables {
            if table.country.to_lowercase() == key {
                return Some(table);
            }
            if table.aliases.iter().any(|alias| alias.to_lowercase() == key) {
                return Some(table);
            }
        }
        None
    }
}

fn parse_table(entry: &Value) -> Result<IncomeTaxTable, LoadError> {
    let malformed = || LoadError::Malformed(RESOURCE.into());
    let object = entry.as_object().ok_or_else(malformed)?;
    let string = |key: &str| {
        object
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(malformed)
    };
    let country = string("country")?.to_uppercase();
    let aliases = object
        .get("aliases")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?
        .iter()
        .map(|alias| alias.as_str().map(str::to_owned).ok_or_else(malformed))
        .collect::<Result<Vec<_>, _>>()?;
    let currency = string("currency")?.to_uppercase();
    let tax_year = object
        .get("taxYear")
        .and_then(Value::as_i64)
        .and_then(|year| i32::try_from(year).ok())
        .ok_or_else(malformed)?;
    let tax_period = match object.get("taxPeriod") {
        None | Some(Value::Null) => tax_year.to_string(),
        Some(Value::String(period)) => period.clone(),
        Some(_) => return Err(malformed()),
    };
    let brackets = object
        .get("brackets")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?
        .iter()
        .map(|entry| {
            let bracket = entry.as_object().ok_or_else(malformed)?;
            let up_to = match bracket.get("upTo") {
                None | Some(Value::Null) => None,
                Some(value) => Some(value.as_f64().ok_or_else(malformed)?),
            };
            let rate = bracket.get("rate").and_then(Value::as_f64).ok_or_else(malformed)?;
            Ok(Bracket { up_to, rate })
        })
        .collect::<Result<Vec<_>, LoadError>>()?;
    let source = object
        .get("source")
        .and_then(Value::as_object)
        .ok_or_else(malformed)?;
    let source_title = source
        .get("title")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(malformed)?;
    let source_url = source
        .get("url")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(malformed)?;
    let note = string("note")?;
    Ok(IncomeTaxTable {
        country,
        aliases,
        currency,
        tax_year,
        tax_period,
        brackets,
        source_title,
        source_url,
        note,
    })
}
