//! CPI-U inflation phrases (`what is $100 from 1990`, `$100 in 1990
//! dollars`, `what will $100 be worth in 2035 at 3%`), ported from
//! Swift's `CPIPhraseLane`.

use super::cpi::CPICatalog;
use super::lane::{
    find_ci, invalid, parse_percent, rates_unavailable, rfind_ci, MoneyResolution, MoneyResolver,
    Outcome,
};
use super::FinancialContext;
use crate::answer::Answer;
use crate::region::NumberFormat;
use crate::text::trim;
use unicode_segmentation::UnicodeSegmentation;

const MAX_LENGTH: usize = 160;

pub(crate) fn try_line(
    line: &str,
    resolve: &MoneyResolver<'_>,
    format: &NumberFormat,
    financial: &FinancialContext,
) -> Option<Outcome> {
    let trimmed = trim(line);
    if trimmed.is_empty() || trimmed.graphemes(true).count() > MAX_LENGTH {
        return None;
    }
    let catalog = financial.cpi.as_ref()?;
    let lower = trimmed.to_lowercase();
    let snapshot_year = catalog.latest_snapshot_year;

    // 10. `what will <money> be worth in <futureYear> at|assuming R% [inflation]`.
    if lower.starts_with("what will ") {
        if let Some(worth_range) = find_ci(trimmed, " be worth in ") {
            let after_prefix = "what will ".len();
            if after_prefix > worth_range.start {
                return None;
            }
            let money_text = &trimmed[after_prefix..worth_range.start];
            let rest = &trimmed[worth_range.end..];
            let Some((year, rate_text)) = split_future_year_and_rate(rest) else {
                return Some(invalid());
            };
            return money_or_outcome(money_text, resolve, |amount, currency| {
                if year <= snapshot_year {
                    return invalid();
                }
                let Some(rate_text) = rate_text else {
                    return invalid();
                };
                let Some(rate) = parse_percent(rate_text, format) else {
                    return invalid();
                };
                let base = 1.0 + rate;
                let years = f64::from(year - snapshot_year);
                if !(base > 0.0) || !base.is_finite() || !(years > 0.0) || years > 1000.0 {
                    return invalid();
                }
                let factor = base.powf(years);
                if !factor.is_finite() || !(factor > 0.0) {
                    return invalid();
                }
                let value = amount / factor;
                if !value.is_finite() {
                    return invalid();
                }
                Outcome::Result(Answer::Money { value, code: currency })
            });
        }
    }

    // 8. `what is <money> in <y1> worth in <y2>`.
    if lower.starts_with("what is ") {
        if let Some(worth_range) = find_ci(trimmed, " worth in ") {
            let after_prefix = "what is ".len();
            if after_prefix > worth_range.start {
                return None;
            }
            let before = &trimmed[after_prefix..worth_range.start];
            let Some(in_range) = rfind_ci(before, " in ") else {
                return None;
            };
            let Some(y1) = parse_year(&before[in_range.end..]) else {
                return None;
            };
            let Some(y2) = parse_year(&trimmed[worth_range.end..]) else {
                return None;
            };
            let money_text = &before[..in_range.start];
            return money_or_outcome(money_text, resolve, |amount, currency| {
                ratio(catalog, y1, y2, amount, currency)
            });
        }
    }

    // 9. `<money> from <y1> is worth what in <y2>`.
    if let (Some(from_range), Some(worth_what)) =
        (find_ci(trimmed, " from "), find_ci(trimmed, " is worth what in "))
    {
        if from_range.end <= worth_what.start {
            let money_text = &trimmed[..from_range.start];
            let y1_text = &trimmed[from_range.end..worth_what.start];
            let y2_text = &trimmed[worth_what.end..];
            if let (Some(y1), Some(y2)) = (parse_year(y1_text), parse_year(y2_text)) {
                return money_or_outcome(money_text, resolve, |amount, currency| {
                    ratio(catalog, y1, y2, amount, currency)
                });
            }
        }
    }

    // 3. `what was <money> worth in <year>`.
    if lower.starts_with("what was ") {
        if let Some(worth_in) = find_ci(trimmed, " worth in ") {
            let after_prefix = "what was ".len();
            if after_prefix > worth_in.start {
                return None;
            }
            let money_text = &trimmed[after_prefix..worth_in.start];
            let Some(year) = parse_year(&trimmed[worth_in.end..]) else {
                return None;
            };
            return money_or_outcome(money_text, resolve, |amount, currency| {
                ratio(catalog, snapshot_year, year, amount, currency)
            });
        }
    }

    // 4. `value of <money> in <year>`.
    if lower.starts_with("value of ") {
        if let Some(in_range) = rfind_ci(trimmed, " in ") {
            let after_prefix = "value of ".len();
            if after_prefix > in_range.start {
                return None;
            }
            let money_text = &trimmed[after_prefix..in_range.start];
            let Some(year) = parse_year(&trimmed[in_range.end..]) else {
                return None;
            };
            return money_or_outcome(money_text, resolve, |amount, currency| {
                ratio(catalog, snapshot_year, year, amount, currency)
            });
        }
    }

    // 5. `<money> is worth what in <year>`.
    if let Some(worth_what) = find_ci(trimmed, " is worth what in ") {
        let money_text = &trimmed[..worth_what.start];
        let Some(year) = parse_year(&trimmed[worth_what.end..]) else {
            return None;
        };
        return money_or_outcome(money_text, resolve, |amount, currency| {
            ratio(catalog, snapshot_year, year, amount, currency)
        });
    }

    // 1/2. `what is <money> from <year>` / `value of <money> from <year>`.
    for prefix in ["what is ", "value of "] {
        if !lower.starts_with(prefix) {
            continue;
        }
        let Some(from_range) = rfind_ci(trimmed, " from ") else {
            continue;
        };
        let after_prefix = prefix.len();
        if after_prefix > from_range.start {
            continue;
        }
        let money_text = &trimmed[after_prefix..from_range.start];
        let Some(year) = parse_year(&trimmed[from_range.end..]) else {
            return None;
        };
        return money_or_outcome(money_text, resolve, |amount, currency| {
            ratio(catalog, year, snapshot_year, amount, currency)
        });
    }

    // 6. `<money> from <year> worth [what today]`.
    if let (Some(from_range), Some(worth_range)) =
        (find_ci(trimmed, " from "), rfind_ci(trimmed, " worth"))
    {
        if from_range.end <= worth_range.start {
            let money_text = &trimmed[..from_range.start];
            let year_text = &trimmed[from_range.end..worth_range.start];
            let tail = trim(&trimmed[worth_range.end..]).to_lowercase();
            if tail.is_empty()
                || tail == "what today"
                || tail == "today"
                || tail == "what"
            {
                let Some(year) = parse_year(year_text) else {
                    return None;
                };
                return money_or_outcome(money_text, resolve, |amount, currency| {
                    ratio(catalog, year, snapshot_year, amount, currency)
                });
            }
        }
    }

    // 7. `<money> in <year> dollars`.
    if lower.ends_with(" dollars") {
        let before = &trimmed[..trimmed.len() - " dollars".len()];
        let Some(in_range) = rfind_ci(before, " in ") else {
            return None;
        };
        let Some(year) = parse_year(&before[in_range.end..]) else {
            return None;
        };
        let money_text = &before[..in_range.start];
        return money_or_outcome(money_text, resolve, |amount, currency| {
            ratio(catalog, year, snapshot_year, amount, currency)
        });
    }

    None
}

fn money_or_outcome(
    text: &str,
    resolve: &MoneyResolver<'_>,
    answer: impl FnOnce(f64, String) -> Outcome,
) -> Option<Outcome> {
    match resolve(trim(text), 0) {
        MoneyResolution::Money { value, code } => Some(answer(value, code)),
        MoneyResolution::None => None,
        MoneyResolution::RatesUnavailable => Some(rates_unavailable()),
        MoneyResolution::Malformed => Some(invalid()),
    }
}

fn year_error(year: i32) -> Outcome {
    Outcome::Error(format!("no CPI data for {year}"))
}

fn ratio(
    catalog: &CPICatalog,
    source_year: i32,
    target_year: i32,
    amount: f64,
    currency: String,
) -> Outcome {
    let Some(source) = catalog.index(source_year) else {
        return year_error(source_year);
    };
    let Some(target) = catalog.index(target_year) else {
        return year_error(target_year);
    };
    if !(source > 0.0) {
        return invalid();
    }
    let value = amount * target / source;
    if !value.is_finite() {
        return invalid();
    }
    Outcome::Result(Answer::Money { value, code: currency })
}

/// `<year> at R% [inflation]` or `<year> assuming|with R% inflation`.
fn split_future_year_and_rate(text: &str) -> Option<(i32, Option<&str>)> {
    let tokens: Vec<&str> = text.split(' ').filter(|token| !token.is_empty()).collect();
    let year = parse_year(tokens.first()?)?;
    if tokens.len() <= 1 {
        return Some((year, None));
    }
    let second = tokens[1].to_lowercase();
    if ["at", "assuming", "with"].contains(&second.as_str()) && tokens.len() >= 3 {
        return Some((year, Some(tokens[2])));
    }
    Some((year, None))
}

/// A strict 4-digit year token.
fn parse_year(text: &str) -> Option<i32> {
    let trimmed = trim(text);
    if trimmed.chars().count() != 4 || !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    trimmed.parse::<i32>().ok()
}
