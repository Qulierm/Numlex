//! The app-global tax configuration, the bundled catalogs and the finance
//! context threaded through evaluation (ported from Swift's
//! `FinancialContext.swift`).

use super::{CPICatalog, IncomeTaxCatalog};
use unicode_segmentation::UnicodeSegmentation;

/// The app-global sales-tax configuration. A missing rate is `None`; the
/// sales-tax lane then fails with its actionable message.
#[derive(Debug, Clone, PartialEq)]
pub struct TaxPreferences {
    /// The selected preset region key (`"AU"`, `"GB"`, ...), or `""`.
    pub preset: String,
    /// The accepted tax name (case-insensitive) beside the built-in aliases.
    pub name: String,
    /// The configured percent rate; `None` means not configured.
    pub rate_percent: Option<f64>,
}

impl Default for TaxPreferences {
    fn default() -> Self {
        Self::defaults()
    }
}

impl TaxPreferences {
    pub const DEFAULT_NAME: &'static str = "Sales Tax";
    pub const MAX_NAME_LENGTH: usize = 40;

    pub fn new(preset: impl Into<String>, name: impl Into<String>, rate_percent: Option<f64>) -> Self {
        let preset = preset.into();
        let name = name.into();
        TaxPreferences {
            preset,
            name: Self::sanitized_name(&name),
            rate_percent: Self::sanitized_rate(rate_percent),
        }
    }

    pub fn defaults() -> Self {
        TaxPreferences {
            preset: String::new(),
            name: Self::DEFAULT_NAME.to_owned(),
            rate_percent: None,
        }
    }

    /// A finite rate in `[0, 100)`; anything else is unconfigured.
    pub fn sanitized_rate(value: Option<f64>) -> Option<f64> {
        value.filter(|v| v.is_finite() && *v >= 0.0 && *v < 100.0)
    }

    pub fn sanitized_name(raw: &str) -> String {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self::DEFAULT_NAME.to_owned();
        }
        trimmed.graphemes(true).take(Self::MAX_NAME_LENGTH).collect()
    }
}

/// One bundled sales-tax preset.
#[derive(Debug, Clone, PartialEq)]
pub struct TaxPreset {
    pub region: String,
    pub name: String,
    pub rate_percent: Option<f64>,
    pub note: String,
    pub source_title: String,
    pub source_url: String,
}

impl TaxPreset {
    pub fn new(
        region: impl Into<String>,
        name: impl Into<String>,
        rate_percent: Option<f64>,
        note: impl Into<String>,
        source_title: impl Into<String>,
        source_url: impl Into<String>,
    ) -> Self {
        TaxPreset {
            region: region.into(),
            name: name.into(),
            rate_percent,
            note: note.into(),
            source_title: source_title.into(),
            source_url: source_url.into(),
        }
    }
}

/// The immutable context every financial evaluation depends on. Catalogs
/// are optional so a context without bundled resources fails closed while
/// all other lanes keep working.
#[derive(Debug, Clone, PartialEq)]
pub struct FinancialContext {
    pub tax: TaxPreferences,
    pub income_tax_tables: Option<IncomeTaxCatalog>,
    pub cpi: Option<CPICatalog>,
}

impl Default for FinancialContext {
    fn default() -> Self {
        Self::defaults()
    }
}

impl FinancialContext {
    pub fn new(
        tax: TaxPreferences,
        income_tax_tables: Option<IncomeTaxCatalog>,
        cpi: Option<CPICatalog>,
    ) -> Self {
        FinancialContext { tax, income_tax_tables, cpi }
    }

    /// The bare Swift `FinancialContext.defaults`: default tax settings
    /// and no catalogs.
    pub fn defaults() -> Self {
        FinancialContext {
            tax: TaxPreferences::defaults(),
            income_tax_tables: None,
            cpi: None,
        }
    }

    /// The bundled catalogs with default tax settings, like Swift's
    /// `FinancialContext.bundled`.
    pub fn bundled() -> Self {
        FinancialContext {
            tax: TaxPreferences::defaults(),
            income_tax_tables: IncomeTaxCatalog::shared().cloned(),
            cpi: CPICatalog::shared().cloned(),
        }
    }

    /// The context of the app's observable settings (bundled catalogs).
    pub fn app(tax: TaxPreferences) -> Self {
        FinancialContext {
            tax,
            income_tax_tables: IncomeTaxCatalog::shared().cloned(),
            cpi: CPICatalog::shared().cloned(),
        }
    }
}
