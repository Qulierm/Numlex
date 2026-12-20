//! The BLS CPI-U annual catalog and its provisional snapshot year
//! (ported from Swift's `CPICatalog.swift`).

use super::catalog::{verify_resource, LoadError};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;

const DATA: &str = include_str!("../../../../resources/NumlexCPI/cpi-u.json");
const MANIFEST: &str = include_str!("../../../../resources/NumlexCPI/sources.json");
const RESOURCE: &str = "cpi-u.json";

static SHARED: LazyLock<Option<CPICatalog>> = LazyLock::new(CPICatalog::embedded);

#[derive(Debug, Clone, PartialEq)]
pub struct Provisional {
    pub year: i32,
    pub months: Vec<i32>,
    pub monthly: HashMap<i32, f64>,
    pub ytd_average: f64,
    pub latest_month: i32,
    pub latest_value: f64,
    pub method: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CPICatalog {
    pub version: String,
    pub snapshot_date: String,
    pub series: String,
    pub source_title: String,
    pub source_url: String,
    pub base_period: String,
    pub annual: HashMap<i32, f64>,
    pub provisional: Option<Provisional>,
    pub latest_annual_year: i32,
    pub latest_snapshot_year: i32,
    pub latest_snapshot_index: f64,
}

impl CPICatalog {
    pub fn shared() -> Option<&'static CPICatalog> {
        SHARED.as_ref()
    }

    pub fn embedded() -> Option<CPICatalog> {
        Self::from_resources(DATA.as_bytes(), MANIFEST).ok()
    }

    pub fn from_resources(data: &[u8], manifest: &str) -> Result<Self, LoadError> {
        let manifest_json = verify_resource(data, manifest, RESOURCE)?;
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
        let series = string("series")?;
        let base_period = string("basePeriod")?;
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
        let annual_object = object
            .get("annual")
            .and_then(Value::as_object)
            .ok_or_else(malformed)?;
        let mut annual = HashMap::with_capacity(annual_object.len());
        for (key, value) in annual_object {
            let year: i32 = key.parse().map_err(|_| LoadError::Malformed(format!("annual.{key}")))?;
            let index = value
                .as_f64()
                .filter(|index| index.is_finite() && *index > 0.0)
                .ok_or_else(|| LoadError::Malformed(format!("annual.{key}")))?;
            annual.insert(year, index);
        }
        if annual.is_empty() {
            return Err(LoadError::Malformed("annual".into()));
        }
        let first_year = 1913;
        let last_year = annual.keys().copied().max().ok_or_else(|| LoadError::Malformed("annual".into()))?;
        let contiguous = last_year >= first_year
            && annual.len() == (last_year - first_year + 1) as usize
            && annual.keys().all(|year| (first_year..=last_year).contains(year));
        let coverage = manifest_json
            .get("annualCoverage")
            .and_then(Value::as_array)
            .filter(|coverage| coverage.len() == 2)
            .and_then(|coverage| Some((coverage[0].as_i64()?, coverage[1].as_i64()?)));
        if !contiguous || coverage != Some((i64::from(first_year), i64::from(last_year))) {
            return Err(LoadError::Malformed("annualCoverage".into()));
        }
        let provisional = match object.get("provisional") {
            None | Some(Value::Null) => None,
            Some(value) => Some(parse_provisional(value)?),
        };
        let integer = |key: &str| {
            object
                .get(key)
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok())
                .ok_or_else(malformed)
        };
        let latest_annual_year = integer("latestAnnualYear")?;
        let latest_snapshot_year = integer("latestSnapshotYear")?;
        let latest_snapshot_index = object
            .get("latestSnapshotIndex")
            .and_then(Value::as_f64)
            .filter(|index| index.is_finite() && *index > 0.0)
            .ok_or_else(|| LoadError::Malformed("latestSnapshotIndex".into()))?;
        Ok(CPICatalog {
            version,
            snapshot_date,
            series,
            source_title,
            source_url,
            base_period,
            annual,
            provisional,
            latest_annual_year,
            latest_snapshot_year,
            latest_snapshot_index,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        version: impl Into<String>,
        snapshot_date: impl Into<String>,
        series: impl Into<String>,
        source_title: impl Into<String>,
        source_url: impl Into<String>,
        base_period: impl Into<String>,
        annual: HashMap<i32, f64>,
        provisional: Option<Provisional>,
        latest_annual_year: i32,
        latest_snapshot_year: i32,
        latest_snapshot_index: f64,
    ) -> Self {
        CPICatalog {
            version: version.into(),
            snapshot_date: snapshot_date.into(),
            series: series.into(),
            source_title: source_title.into(),
            source_url: source_url.into(),
            base_period: base_period.into(),
            annual,
            provisional,
            latest_annual_year,
            latest_snapshot_year,
            latest_snapshot_index,
        }
    }

    /// The index for a year: an annual average, or the provisional YTD
    /// for the provisional year. `None` outside the table.
    pub fn index(&self, year: i32) -> Option<f64> {
        if let Some(value) = self.annual.get(&year) {
            return Some(*value);
        }
        if let Some(provisional) = &self.provisional {
            if provisional.year == year {
                return Some(provisional.ytd_average);
            }
        }
        None
    }

    pub fn is_supported(&self, year: i32) -> bool {
        self.index(year).is_some()
    }
}

fn parse_provisional(value: &Value) -> Result<Provisional, LoadError> {
    let malformed = || LoadError::Malformed(RESOURCE.into());
    let object = value.as_object().ok_or_else(malformed)?;
    let integer = |key: &str| {
        object
            .get(key)
            .and_then(Value::as_i64)
            .and_then(|value| i32::try_from(value).ok())
            .ok_or_else(malformed)
    };
    let year = integer("year")?;
    let months = object
        .get("months")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?
        .iter()
        .map(|month| {
            month
                .as_i64()
                .and_then(|value| i32::try_from(value).ok())
                .ok_or_else(malformed)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let monthly_object = object
        .get("monthly")
        .and_then(Value::as_object)
        .ok_or_else(malformed)?;
    let mut monthly = HashMap::with_capacity(monthly_object.len());
    for (key, value) in monthly_object {
        let month: i32 = key.parse().unwrap_or(0);
        let index = value.as_f64().ok_or_else(malformed)?;
        monthly.insert(month, index);
    }
    let ytd_average = object.get("ytdAverage").and_then(Value::as_f64).ok_or_else(malformed)?;
    let latest_month = integer("latestMonth")?;
    let latest_value = object.get("latestValue").and_then(Value::as_f64).ok_or_else(malformed)?;
    let method = object
        .get("method")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(malformed)?;
    Ok(Provisional { year, months, monthly, ytd_average, latest_month, latest_value, method })
}
