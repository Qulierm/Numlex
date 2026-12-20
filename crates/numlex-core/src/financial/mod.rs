//! Financial phrases and their bundles: investments, loans, sales tax,
//! income tax and CPI inflation (ported from Swift's Package 2).

mod catalog;
mod cpi;
mod cpi_lane;
mod context;
mod income_tax;
mod income_tax_lane;
mod lane;
mod tax_lane;
mod tax_preset;

pub use catalog::LoadError;
pub use context::{FinancialContext, TaxPreferences, TaxPreset};
pub use cpi::{CPICatalog, Provisional};
pub use income_tax::{Bracket, IncomeTaxCatalog, IncomeTaxTable};
pub use lane::{
    environment_money, evaluate, invalid, rates_unavailable, try_line, MoneyResolution,
    MoneyResolver, Outcome,
};
pub use tax_lane::accepted_names;
pub use tax_preset::{TaxPresetCatalog, TaxPresets};

use std::sync::LazyLock;

/// The default context used when a line evaluation does not supply one.
pub static DEFAULTS: LazyLock<FinancialContext> = LazyLock::new(FinancialContext::defaults);
