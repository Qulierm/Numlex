//! Configured sales-tax phrases (`$300 + VAT`, `VAT on $300`,
//! `pre-tax price of $345`, ...), ported from Swift's `TaxPhraseLane`.

use super::lane::{
    drop_prefix_chars, drop_suffix_chars, rates_unavailable, invalid, MoneyResolution, MoneyResolver,
    Outcome,
};
use super::{FinancialContext, TaxPreferences};
use crate::answer::Answer;
use crate::text::trim;
use unicode_segmentation::UnicodeSegmentation;

const MISSING_RATE_MESSAGE: &str = "set sales tax in Settings → Tax";
const MAX_LENGTH: usize = 120;

/// The one case-insensitive registry: built-in aliases plus the configured
/// custom name.
pub fn accepted_names(configured: &str) -> Vec<String> {
    let mut names = vec!["sales tax".to_owned(), "vat".to_owned(), "gst".to_owned()];
    let custom = configured.trim().to_lowercase();
    if !custom.is_empty() && !names.contains(&custom) {
        names.push(custom);
    }
    names
}

fn rate_fraction(tax: &TaxPreferences) -> Option<f64> {
    let percent = tax.rate_percent?;
    percent.is_finite().then(|| percent / 100.0)
}

fn missing_rate() -> Outcome {
    Outcome::Error(MISSING_RATE_MESSAGE.to_owned())
}

fn gross(resolution: MoneyResolution, tax: &TaxPreferences) -> Outcome {
    let MoneyResolution::Money { value, code } = resolution else {
        return if resolution == MoneyResolution::RatesUnavailable {
            rates_unavailable()
        } else {
            invalid()
        };
    };
    let Some(rate) = rate_fraction(tax) else { return missing_rate() };
    let result = value * (1.0 + rate);
    if !result.is_finite() {
        return invalid();
    }
    Outcome::Result(Answer::Money { value: result, code })
}

fn net(resolution: MoneyResolution, tax: &TaxPreferences) -> Outcome {
    let MoneyResolution::Money { value, code } = resolution else {
        return if resolution == MoneyResolution::RatesUnavailable {
            rates_unavailable()
        } else {
            invalid()
        };
    };
    let Some(rate) = rate_fraction(tax) else { return missing_rate() };
    let divisor = 1.0 + rate;
    if divisor == 0.0 {
        return invalid();
    }
    let result = value / divisor;
    if !result.is_finite() {
        return invalid();
    }
    Outcome::Result(Answer::Money { value: result, code })
}

pub(crate) fn try_line(
    line: &str,
    resolve: &MoneyResolver<'_>,
    financial: &FinancialContext,
) -> Option<Outcome> {
    let trimmed = trim(line);
    if trimmed.is_empty() || trimmed.graphemes(true).count() > MAX_LENGTH {
        return None;
    }
    let tax = &financial.tax;
    let names = accepted_names(&tax.name);
    let lower = trimmed.to_lowercase();

    // A. `<name> on <money>` -> the tax amount on the net.
    for name in &names {
        let prefix = format!("{name} on ");
        if !lower.starts_with(&prefix) {
            continue;
        }
        let body = trim(drop_prefix_chars(trimmed, prefix.chars().count()));
        let resolution = resolve(body, 0);
        return Some(match resolution {
            MoneyResolution::Money { value, code } => match rate_fraction(tax) {
                Some(rate) => {
                    let result = value * rate;
                    if result.is_finite() {
                        Outcome::Result(Answer::Money { value: result, code })
                    } else {
                        invalid()
                    }
                }
                None => missing_rate(),
            },
            MoneyResolution::RatesUnavailable => rates_unavailable(),
            MoneyResolution::Malformed | MoneyResolution::None => invalid(),
        });
    }

    // D/E. `pre-tax price of <money>` / `gross price of <money>`.
    for (prefix, is_net) in
        [("pre-tax price of ", true), ("gross price of ", false)]
    {
        if lower.starts_with(prefix) {
            let body = drop_prefix_chars(trimmed, prefix.chars().count());
            let resolution = resolve(body, 0);
            return Some(if is_net {
                net(resolution, tax)
            } else {
                gross(resolution, tax)
            });
        }
    }

    // B/C/F. `<money> +|including <name>` / `<money> - <name>`.
    for name in &names {
        for suffix in [format!(" + {name}"), format!(" including {name}")] {
            if !lower.ends_with(&suffix) {
                continue;
            }
            let body = trim(drop_suffix_chars(trimmed, suffix.chars().count()));
            if body.is_empty() {
                return Some(invalid());
            }
            let resolution = resolve(body, 0);
            if !matches!(resolution, MoneyResolution::Money { .. }) {
                return None;
            }
            return Some(gross(resolution, tax));
        }
        let suffix = format!(" - {name}");
        if lower.ends_with(&suffix) {
            let body = trim(drop_suffix_chars(trimmed, suffix.chars().count()));
            if body.is_empty() {
                return Some(invalid());
            }
            let resolution = resolve(body, 0);
            if !matches!(resolution, MoneyResolution::Money { .. }) {
                return None;
            }
            return Some(net(resolution, tax));
        }
    }

    None
}
