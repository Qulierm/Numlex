//! Finance phrases and their catalogs: the user-facing examples, the
//! Swift edge/error cases, named and linked money operands, and the
//! bundled dataset contracts.

use numlex_core::answer::Answer;
use numlex_core::dates::Date;
use numlex_core::display;
use numlex_core::financial::{
    CPICatalog, FinancialContext, IncomeTaxCatalog, LoadError, TaxPreferences,
    TaxPresetCatalog, TaxPresets,
};
use numlex_core::line::{self, Context};
use numlex_core::names::Names;
use numlex_core::number::NumericKind;
use numlex_core::rates::Rates;
use numlex_core::reference::{self, AnswerReference};
use numlex_core::region::NumberFormat;
use numlex_core::sheet::{self, LineResult};
use numlex_core::units::UnitContext;
use std::collections::HashMap;

fn context_for<'a>(
    format: &'a NumberFormat,
    rates: &'a Rates,
    units: &'a UnitContext,
    financial: &'a FinancialContext,
) -> Context<'a> {
    Context {
        format,
        units,
        rates,
        financial: Some(financial),
        temporal: None,
        today: Date::new(2026, 3, 15),
        random: None,
        local_units: None,
        decimal_places: 10,
        weather: None,
        geo: None,
    }
}

fn evaluate(
    line: &str,
    financial: &FinancialContext,
    rates: &Rates,
) -> Option<Answer> {
    let format = NumberFormat::legacy();
    let units = UnitContext::default();
    let context = context_for(&format, rates, &units, financial);
    let mut names = Names::default();
    line::evaluate(line, &mut names, &context)
}

fn shown(answer: &Answer) -> String {
    let format = NumberFormat::legacy();
    display::row(&LineResult::Answer(answer.clone()), 10, &format)
        .unwrap_or_else(|| "-".into())
}

fn money(answer: Option<Answer>) -> (f64, String) {
    match answer {
        Some(Answer::Money { value, code }) => (value, code),
        other => panic!("expected money, got {other:?}"),
    }
}

fn error(answer: Option<Answer>) -> String {
    match answer {
        Some(Answer::Error(message)) => message.into_owned(),
        other => panic!("expected an error, got {other:?}"),
    }
}

fn close(actual: f64, expected: f64, tolerance: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: expected {expected}, got {actual}"
    );
}

fn rates_with_eur() -> Rates {
    let mut rates = HashMap::new();
    rates.insert("USD".to_owned(), 1.0);
    rates.insert("EUR".to_owned(), 0.9);
    Rates { base: "USD".into(), rates }
}

fn cpi_context() -> FinancialContext {
    FinancialContext::new(
        TaxPreferences::defaults(),
        None,
        Some(CPICatalog::shared().expect("CPI catalog").clone()),
    )
}

fn income_context() -> FinancialContext {
    FinancialContext::new(
        TaxPreferences::defaults(),
        Some(IncomeTaxCatalog::shared().expect("income catalog").clone()),
        None,
    )
}

fn tax_context(name: &str, rate: Option<f64>) -> FinancialContext {
    FinancialContext::new(
        TaxPreferences::new("GB", name, rate),
        None,
        None,
    )
}

#[test]
fn not_implemented_examples_are_answered() {
    let defaults = FinancialContext::defaults();
    let rates = Rates::default();

    let (value, code) = money(evaluate("$1000 after 3 years at 5%", &defaults, &rates));
    assert_eq!(code, "USD");
    close(value, 1157.6250000000002, 1e-12, "investment");
    let answer = evaluate("$1000 after 3 years at 5%", &defaults, &rates).unwrap();
    assert_eq!(shown(&answer), "$1,157.63");

    // Swift's grammar puts the rate after the years; the reversed
    // wording is the same strict error as Swift 5.0.1.
    assert_eq!(
        error(evaluate("interest on $1000 at 5% for 2 years", &defaults, &rates)),
        "Invalid financial expression"
    );
    let (value, _) = money(evaluate(
        "interest on $1000 for 2 years at 5%",
        &defaults,
        &rates,
    ));
    close(value, 102.5, 1e-12, "interest");
    assert_eq!(
        shown(&evaluate("interest on $1000 for 2 years at 5%", &defaults, &rates).unwrap()),
        "$102.50"
    );

    let (value, _) = money(evaluate(
        "present value of $1000 after 10 years at 5%",
        &defaults,
        &rates,
    ));
    close(value, 613.9132535407591, 1e-12, "present value");
    assert_eq!(
        shown(&evaluate(
            "present value of $1000 after 10 years at 5%",
            &defaults,
            &rates
        )
        .unwrap()),
        "$613.91"
    );

    let (value, _) = money(evaluate(
        "monthly repayment on $10000 over 5 years at 6%",
        &defaults,
        &rates,
    ));
    close(value, 193.32801529428278, 1e-11, "loan repayment");
    assert_eq!(
        shown(&evaluate(
            "monthly repayment on $10000 over 5 years at 6%",
            &defaults,
            &rates
        )
        .unwrap()),
        "$193.33"
    );

    let roi = evaluate("$1000 invested $1500 returned", &defaults, &rates).unwrap();
    match roi {
        Answer::Number { value, kind: NumericKind::Multiplier, .. } => {
            close(value, 0.5, 1e-15, "ROI");
        }
        other => panic!("expected multiplier, got {other:?}"),
    }
    assert_eq!(
        shown(&evaluate("$1000 invested $1500 returned", &defaults, &rates).unwrap()),
        "0.5x"
    );

    let cagr = evaluate(
        "annual return on $1000 invested $1500 returned after 3 years",
        &defaults,
        &rates,
    )
    .unwrap();
    match cagr {
        Answer::Number { value, kind: NumericKind::Percent, .. } => {
            close(value, 0.14471424255333187, 1e-15, "CAGR");
        }
        other => panic!("expected percent, got {other:?}"),
    }
    assert_eq!(
        shown(&evaluate(
            "annual return on $1000 invested $1500 returned after 3 years",
            &defaults,
            &rates
        )
        .unwrap()),
        "14.4714242553%"
    );

    let cpi = cpi_context();
    for line in ["what is $100 from 1990", "$100 in 1990 dollars"] {
        let (value, code) = money(evaluate(line, &cpi, &rates));
        assert_eq!(code, "USD");
        close(value, 253.7528691660291, 1e-10, line);
        assert_eq!(shown(&evaluate(line, &cpi, &rates).unwrap()), "$253.75");
    }

    let tax = tax_context("VAT", Some(15.0));
    let (value, _) = money(evaluate("$100 + VAT", &tax, &rates));
    close(value, 115.0, 1e-12, "VAT gross");
    assert_eq!(shown(&evaluate("$100 + VAT", &tax, &rates).unwrap()), "$115.00");
    let (value, _) = money(evaluate("VAT on $100", &tax, &rates));
    close(value, 15.0, 1e-15, "VAT amount");
    assert_eq!(shown(&evaluate("VAT on $100", &tax, &rates).unwrap()), "$15.00");
    let (value, _) = money(evaluate("pre-tax price of $120", &tax, &rates));
    close(value, 104.34782608695653, 1e-12, "pre-tax price");
    assert_eq!(
        shown(&evaluate("pre-tax price of $120", &tax, &rates).unwrap()),
        "$104.35"
    );

    let income = income_context();
    let rates = rates_with_eur();
    let (value, code) =
        money(evaluate("income tax on $80000 in Germany", &income, &rates));
    assert_eq!(code, "USD");
    close(value, 15725.93333333333, 1e-9, "German income tax");
    assert_eq!(
        shown(&evaluate("income tax on $80000 in Germany", &income, &rates).unwrap()),
        "$15,725.93"
    );
}

#[test]
fn swift_edge_and_error_cases() {
    let defaults = FinancialContext::defaults();
    let rates = Rates::default();
    for line in [
        "$1,000 after 0 years at 7%",
        "$1,000 after -3 years at 7%",
        "$1,000 after 3 years at 7% compounding hourly",
        "$1,000 after 3 years at 7% compounding",
        "$1,000 after 3 years at 7% extra",
        "$1,000 after 3 years at -1200%",
        "$1,000 after 3.5 years at -400%",
        "$0 invested $500 returned",
        "annual return on $0 invested $500 returned after 3 years",
        "annual return on $100 invested $0 returned after 3 years",
        "annual return on $100 invested $200 returned after 0 years",
        "monthly repayment on $10,000 over 0 years at 6%",
        "monthly repayment on $10,000 over -2 years at 6%",
        "monthly repayment on $10,000 over 6 years at 100%",
        "monthly repayment on $10,000 over 6 years at 150%",
        "monthly repayment on 10,000 over 6 years at 6%",
        "VAT on my lunch",
        "interest on my savings is low",
    ] {
        assert_eq!(error(evaluate(line, &defaults, &rates)), "Invalid financial expression", "{line}");
    }
    // A frequency the lane does not own falls through to the generic
    // expression error, exactly as in Swift.
    assert_eq!(
        error(evaluate("weekly repayment on $10,000 over 6 years at 6%", &defaults, &rates)),
        "Invalid expression"
    );

    let negative_roi = evaluate("$100 invested $0 returned", &defaults, &rates).unwrap();
    match negative_roi {
        Answer::Number { value, kind: NumericKind::Multiplier, .. } => {
            close(value, -1.0, 1e-15, "negative ROI");
        }
        other => panic!("expected multiplier, got {other:?}"),
    }
    assert_eq!(shown(&negative_roi), "-1x");

    // Missing tax configuration is the exact actionable message.
    for line in [
        "$300 + VAT",
        "VAT on $300",
        "pre-tax price of $345",
        "gross price of $300",
        "$300 including VAT",
    ] {
        assert_eq!(
            error(evaluate(line, &defaults, &rates)),
            "set sales tax in Settings → Tax",
            "{line}"
        );
    }
    let invalid_tax = tax_context("VAT", Some(150.0));
    assert_eq!(
        error(evaluate("$300 + VAT", &invalid_tax, &rates)),
        "set sales tax in Settings → Tax"
    );
    // Unrelated prose is not owned by the tax lane.
    assert_eq!(evaluate("I paid VAT yesterday", &invalid_tax, &rates), None);
    // The explicit percentage phrase stays independent of settings.
    assert_eq!(
        shown(&evaluate("sales tax 8% of $120", &defaults, &rates).unwrap()),
        "$9.60"
    );

    let income = income_context();
    assert_eq!(
        error(evaluate("income tax on $75,000 in Atlantis", &income, &rates)),
        "no tax table for Atlantis"
    );
    assert_eq!(
        error(evaluate("income tax on $75,000 in US", &defaults, &rates)),
        "no tax table for the configured region"
    );
    assert_eq!(
        error(evaluate("income tax on -$5,000 in US", &income, &rates)),
        "Invalid financial expression"
    );
    // Cross-currency missing pair is `Rates unavailable`.
    let mut usd_only = HashMap::new();
    usd_only.insert("USD".to_owned(), 1.0);
    let usd_only = Rates { base: "USD".into(), rates: usd_only };
    assert_eq!(
        error(evaluate("income tax on €72,000 in US", &income, &usd_only)),
        "Rates unavailable"
    );
    let rates = rates_with_eur();
    assert_eq!(
        shown(&evaluate("tax rate on €72,000 in US", &income, &rates).unwrap()),
        "10.9625%"
    );

    let cpi = cpi_context();
    assert_eq!(
        error(evaluate("what is $1,000 from 1900", &cpi, &rates)),
        "no CPI data for 1900"
    );
    assert_eq!(
        error(evaluate("what was $1,000 worth in 2099", &cpi, &rates)),
        "no CPI data for 2099"
    );
    for line in [
        "what will $1,000 be worth in 2035",
        "what will $1,000 be worth in 2020 at 3%",
        "what will $1,000 be worth in 2035 at -200%",
    ] {
        assert_eq!(error(evaluate(line, &cpi, &Rates::default())), "Invalid financial expression", "{line}");
    }
    // Without the catalog the lane is inactive and ordinary money stays.
    assert_eq!(
        shown(&evaluate("$600", &defaults, &Rates::default()).unwrap()),
        "$600.00"
    );
}

#[test]
fn named_money_operands_resolve() {
    let format = NumberFormat::legacy();
    let rates = Rates::default();
    let units = UnitContext::default();
    let defaults = FinancialContext::defaults();
    let context = context_for(&format, &rates, &units, &defaults);
    let mut names = Names::default();
    let rows = sheet::evaluate(
        "monthly rent = $1,000\nmonthly rent after 3 years at 7%",
        &mut names,
        &context,
    );
    assert_eq!(rows.len(), 2);
    assert_eq!(
        display::row(&rows[1].result, 10, &format).as_deref(),
        Some("$1,225.04")
    );

    let cpi = cpi_context();
    let context = context_for(&format, &rates, &units, &cpi);
    let mut names = Names::default();
    let rows = sheet::evaluate(
        "pay = $1,000\nwhat is pay from 1990",
        &mut names,
        &context,
    );
    assert_eq!(rows.len(), 2);
    assert_eq!(
        display::row(&rows[1].result, 10, &format).as_deref(),
        Some("$2,537.53")
    );
}

#[test]
fn token_money_operands_resolve() {
    let format = NumberFormat::legacy();
    let rates = Rates::default();
    let units = UnitContext::default();
    let marker = "\u{fffc}";
    let defaults = FinancialContext::defaults();
    let context = context_for(&format, &rates, &units, &defaults);

    let content = format!("$1,000\n{marker} after 3 years at 7%");
    let references = vec![AnswerReference {
        source_line_id: "a".into(),
        label_line: 1,
        location: 7,
    }];
    let ids = vec!["a".to_owned(), "b".to_owned()];
    let mut names = Names::default();
    let resolved = reference::resolve(&content, &ids, &references, &mut names, &context);
    assert_eq!(
        display::row(&resolved.lines[1].result, 10, &format).as_deref(),
        Some("$1,225.04")
    );

    let content = format!(
        "$500\n$1,500\n{marker} invested {marker} returned"
    );
    let references = vec![
        AnswerReference { source_line_id: "a".into(), label_line: 1, location: 12 },
        AnswerReference { source_line_id: "b".into(), label_line: 2, location: 23 },
    ];
    let ids = vec!["a".to_owned(), "b".to_owned(), "c".to_owned()];
    let mut names = Names::default();
    let resolved = reference::resolve(&content, &ids, &references, &mut names, &context);
    assert_eq!(
        display::row(&resolved.lines[2].result, 10, &format).as_deref(),
        Some("2x")
    );

    let cpi = cpi_context();
    let context = context_for(&format, &rates, &units, &cpi);
    let content = format!("$1,000\n{marker} in 1990 dollars");
    let references = vec![AnswerReference {
        source_line_id: "a".into(),
        label_line: 1,
        location: 7,
    }];
    let ids = vec!["a".to_owned(), "b".to_owned()];
    let mut names = Names::default();
    let resolved = reference::resolve(&content, &ids, &references, &mut names, &context);
    assert_eq!(
        display::row(&resolved.lines[1].result, 10, &format).as_deref(),
        Some("$2,537.53")
    );
}

#[test]
fn tax_preferences_sanitize_and_default() {
    let defaults = TaxPreferences::defaults();
    assert_eq!(defaults.preset, "");
    assert_eq!(defaults.name, "Sales Tax");
    assert_eq!(defaults.rate_percent, None);
    assert_eq!(TaxPreferences::default(), defaults);

    assert_eq!(TaxPreferences::sanitized_rate(Some(150.0)), None);
    assert_eq!(TaxPreferences::sanitized_rate(Some(100.0)), None);
    assert_eq!(TaxPreferences::sanitized_rate(Some(-1.0)), None);
    assert_eq!(TaxPreferences::sanitized_rate(Some(f64::NAN)), None);
    assert_eq!(TaxPreferences::sanitized_rate(Some(0.0)), Some(0.0));
    assert_eq!(TaxPreferences::sanitized_rate(Some(99.5)), Some(99.5));
    assert_eq!(TaxPreferences::sanitized_name("  "), "Sales Tax");
    assert_eq!(TaxPreferences::sanitized_name("  My Tax  "), "My Tax");
    let long = "x".repeat(60);
    assert_eq!(TaxPreferences::sanitized_name(&long).len(), 40);
    let invalid = TaxPreferences::new("GB", "VAT", Some(150.0));
    assert_eq!(invalid.name, "VAT");
    assert_eq!(invalid.rate_percent, None);
}

#[test]
fn financial_context_constructors() {
    let defaults = FinancialContext::defaults();
    assert_eq!(defaults.tax, TaxPreferences::defaults());
    assert!(defaults.income_tax_tables.is_none());
    assert!(defaults.cpi.is_none());

    let bundled = FinancialContext::bundled();
    assert_eq!(bundled.tax, TaxPreferences::defaults());
    assert!(bundled.income_tax_tables.is_some());
    assert!(bundled.cpi.is_some());

    let tax = TaxPreferences::new("DE", "VAT", Some(19.0));
    let app = FinancialContext::app(tax.clone());
    assert_eq!(app.tax, tax);
    assert!(app.income_tax_tables.is_some());
    assert!(app.cpi.is_some());
}

#[test]
fn bundled_catalogs_match_the_swift_datasets() {
    let manifest =
        include_str!("../../../resources/NumlexIncomeTax/sources.json");
    let tampered = IncomeTaxCatalog::from_resources(b"{}", manifest).unwrap_err();
    assert_eq!(tampered, LoadError::IntegrityFailure("income-tax.json".into()));

    let income = IncomeTaxCatalog::shared().expect("income-tax catalog");
    assert_eq!(income.version, "income-tax-2026.2");
    assert_eq!(income.tables.len(), 10);
    let expected_countries = ["US", "GB", "AU", "CA", "DE", "FR", "NL", "IN", "RU", "JP"];
    for country in expected_countries {
        let table = income.table(country).unwrap();
        assert!(!table.aliases.is_empty());
        assert!(!table.currency.is_empty());
        assert!(!table.tax_period.is_empty());
        assert!(!table.source_title.is_empty());
        assert!(table.source_url.starts_with("https://"));
        assert!(!table.note.is_empty());
        assert!(!table.brackets.is_empty());
        assert_eq!(table.tax(0.0), 0.0);
        assert_eq!(table.brackets.last().unwrap().up_to, None);
    }
    let periods = [
        ("US", "2026"),
        ("GB", "2026/27"),
        ("DE", "2026"),
        ("FR", "2026 (income 2025)"),
        ("NL", "2026"),
        ("JP", "2026"),
        ("RU", "2026"),
        ("AU", "2026-27"),
        ("CA", "2026"),
        ("IN", "FY 2026-27 (AY 2027-28)"),
    ];
    for (country, period) in periods {
        assert_eq!(income.table(country).unwrap().tax_period, period);
    }
    assert_eq!(income.table("usa").unwrap().country, "US");
    assert_eq!(income.table("United States").unwrap().country, "US");
    assert_eq!(income.table("Germany").unwrap().country, "DE");

    let presets = TaxPresetCatalog::shared().expect("tax preset catalog");
    assert_eq!(presets.version, "tax-presets-2026.2");
    assert_eq!(presets.presets.len(), 25);
    assert_eq!(presets.preset("AU").unwrap().rate_percent, Some(10.0));
    assert_eq!(presets.preset("GB").unwrap().rate_percent, Some(20.0));
    assert_eq!(presets.preset("DE").unwrap().rate_percent, Some(19.0));
    assert_eq!(presets.preset("NL").unwrap().rate_percent, Some(21.0));
    assert_eq!(presets.preset("US").unwrap().rate_percent, None);
    assert!(presets.preset("US").unwrap().source_url.contains("irs.gov"));
    assert_eq!(TaxPresets::version(), "tax-presets-2026.2");
    assert_eq!(TaxPresets::all().len(), 25);
    assert_eq!(TaxPresets::preset("gb").unwrap().region, "GB");
    let mut regions = std::collections::HashSet::new();
    for preset in &presets.presets {
        assert!(regions.insert(preset.region.clone()));
        assert!(!preset.name.is_empty());
        assert!(!preset.note.is_empty());
        assert!(!preset.source_title.is_empty());
        assert!(preset.source_url.starts_with("https://"));
        if let Some(rate) = preset.rate_percent {
            assert!(rate.is_finite() && (0.0..100.0).contains(&rate));
        }
    }

    let cpi = CPICatalog::shared().expect("CPI catalog");
    assert_eq!(cpi.version, "cpi-u-2026.1");
    assert_eq!(cpi.series, "CUUR0000SA0");
    assert_eq!(cpi.base_period, "1982-84=100");
    assert_eq!(cpi.annual.len(), 113);
    assert_eq!(cpi.annual.get(&1913), Some(&9.9));
    assert_eq!(cpi.annual.get(&2013), Some(&232.957));
    assert_eq!(cpi.annual.get(&2019), Some(&255.657));
    assert_eq!(cpi.annual.get(&2025), Some(&321.943));
    assert_eq!(cpi.latest_annual_year, 2025);
    assert_eq!(cpi.latest_snapshot_year, 2026);
    assert_eq!(cpi.latest_snapshot_index, 331.655);
    let provisional = cpi.provisional.as_ref().expect("provisional CPI");
    assert_eq!(provisional.months, vec![1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(provisional.latest_month, 8);
    assert_eq!(provisional.latest_value, 334.98);
    assert_eq!(provisional.ytd_average, 331.655);
    assert!(!provisional.method.is_empty());
    assert!(cpi.source_url.starts_with("https://"));
    assert_eq!(cpi.index(2026), Some(331.655));
    assert_eq!(cpi.index(1912), None);
    assert!(cpi.is_supported(1990));
    assert!(!cpi.is_supported(1900));
}
