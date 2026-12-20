//! Estimated income-tax phrases (`income tax on <money> in <country>`,
//! `income after tax on ...`, `tax rate on ...`), ported from Swift's
//! `IncomeTaxPhraseLane`.

use super::lane::{
    drop_prefix_chars, invalid, rates_unavailable, rfind_ci, MoneyResolution, MoneyResolver, Outcome,
};
use super::FinancialContext;
use crate::answer::Answer;
use crate::number::NumericKind;
use crate::rates::Rates;
use crate::text::trim;
use unicode_segmentation::UnicodeSegmentation;

const MAX_LENGTH: usize = 120;

#[derive(Clone, Copy)]
enum Form {
    IncomeTax,
    IncomeAfterTax,
    TaxRate,
}

pub(crate) fn try_line(
    line: &str,
    resolve: &MoneyResolver<'_>,
    rates: &Rates,
    financial: &FinancialContext,
) -> Option<Outcome> {
    let trimmed = trim(line);
    if trimmed.is_empty() || trimmed.graphemes(true).count() > MAX_LENGTH {
        return None;
    }
    let lower = trimmed.to_lowercase();
    for (head, form) in [
        ("income after tax on ", Form::IncomeAfterTax),
        ("income tax on ", Form::IncomeTax),
        ("tax rate on ", Form::TaxRate),
    ] {
        if !lower.starts_with(head) {
            continue;
        }
        return Some(evaluate(
            drop_prefix_chars(trimmed, head.chars().count()),
            form,
            resolve,
            rates,
            financial,
        ));
    }
    None
}

fn evaluate(
    body: &str,
    form: Form,
    resolve: &MoneyResolver<'_>,
    rates: &Rates,
    financial: &FinancialContext,
) -> Outcome {
    let Some(catalog) = financial.income_tax_tables.as_ref() else {
        return Outcome::Error("no tax table for the configured region".into());
    };
    let body = trim(body);
    let Some(range) = rfind_ci(body, " in ") else {
        return invalid();
    };
    let money_text = trim(&body[..range.start]);
    let country = trim(&body[range.end..]);
    if money_text.is_empty() || country.is_empty() {
        return invalid();
    }
    let Some(table) = catalog.table(country) else {
        return Outcome::Error(format!("no tax table for {country}"));
    };
    let resolution = resolve(money_text, 0);
    let MoneyResolution::Money { value, code } = resolution else {
        if resolution == MoneyResolution::RatesUnavailable {
            return rates_unavailable();
        }
        return invalid();
    };
    if !value.is_finite() || value < 0.0 {
        return invalid();
    }
    let code = code.to_uppercase();
    let factor = if code == table.currency {
        1.0
    } else {
        match rates.rate(&code, &table.currency) {
            Some(factor) if factor.is_finite() && factor > 0.0 => factor,
            _ => return rates_unavailable(),
        }
    };
    let local_income = value * factor;
    if !local_income.is_finite() || local_income < 0.0 {
        return invalid();
    }
    let local_tax = table.tax(local_income);
    if !local_tax.is_finite() {
        return invalid();
    }
    match form {
        Form::TaxRate => {
            let rate = if local_income > 0.0 {
                local_tax / local_income
            } else {
                0.0
            };
            if !rate.is_finite() {
                return invalid();
            }
            Outcome::Result(Answer::Number {
                value: rate,
                unit: None,
                kind: NumericKind::Percent,
                fraction: None,
            })
        }
        Form::IncomeTax | Form::IncomeAfterTax => {
            let local_result = if matches!(form, Form::IncomeTax) {
                local_tax
            } else {
                local_income - local_tax
            };
            let result = if factor == 1.0 {
                local_result
            } else {
                local_result / factor
            };
            if !result.is_finite() {
                return invalid();
            }
            Outcome::Result(Answer::Money { value: result, code })
        }
    }
}
