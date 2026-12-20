//! Financial phrase rows recorded from the Swift engine. Each row is
//! `context <tab> input <tab> result <tab> shown <tab> copy`.

use numlex_core::answer::Answer;
use numlex_core::dates::Date;
use numlex_core::display;
use numlex_core::financial::{
    CPICatalog, FinancialContext, IncomeTaxCatalog, TaxPreferences,
};
use numlex_core::format::shortest;
use numlex_core::line::{self, Context};
use numlex_core::names::Names;
use numlex_core::number::NumericKind;
use numlex_core::rates::Rates;
use numlex_core::region::{NumberFormat, NumberRegion, RegionalPreferences};
use numlex_core::sheet::LineResult;
use numlex_core::units::UnitContext;
use std::collections::HashMap;

struct Fixture {
    format: NumberFormat,
    rates: Rates,
    financial: FinancialContext,
}

fn west() -> NumberFormat {
    let prefs = RegionalPreferences {
        region: NumberRegion::WesternEurope,
        ..Default::default()
    };
    NumberFormat::resolve(Some(&prefs), (".", ","))
}

fn rates_with(eur: Option<f64>) -> Rates {
    let mut rates = HashMap::new();
    rates.insert("USD".to_owned(), 1.0);
    if let Some(eur) = eur {
        rates.insert("EUR".to_owned(), eur);
    }
    Rates { base: "USD".into(), rates }
}

fn fixture(key: &str) -> Fixture {
    let defaults = FinancialContext::defaults;
    let income = || IncomeTaxCatalog::shared().cloned();
    let cpi = || CPICatalog::shared().cloned();
    let tax = |preset: &str, name: &str, rate: f64| {
        TaxPreferences::new(preset, name, Some(rate))
    };
    match key {
        "defaults" => Fixture {
            format: NumberFormat::legacy(),
            rates: Rates::default(),
            financial: defaults(),
        },
        "app" => Fixture {
            format: NumberFormat::legacy(),
            rates: Rates::default(),
            financial: FinancialContext::app(TaxPreferences::defaults()),
        },
        "appTax" => Fixture {
            format: NumberFormat::legacy(),
            rates: Rates::default(),
            financial: FinancialContext::app(tax("GB", "VAT", 15.0)),
        },
        "tax15" => Fixture {
            format: NumberFormat::legacy(),
            rates: Rates::default(),
            financial: FinancialContext::new(tax("GB", "VAT", 15.0), None, None),
        },
        "tax8" => Fixture {
            format: NumberFormat::legacy(),
            rates: Rates::default(),
            financial: FinancialContext::new(tax("", "Sales Tax", 8.0), None, None),
        },
        "taxCustom" => Fixture {
            format: NumberFormat::legacy(),
            rates: Rates::default(),
            financial: FinancialContext::new(tax("", "My Tax", 15.0), None, None),
        },
        "taxUS0" => Fixture {
            format: NumberFormat::legacy(),
            rates: Rates::default(),
            financial: FinancialContext::new(tax("US", "Sales Tax", 0.0), None, None),
        },
        "tax150" => Fixture {
            format: NumberFormat::legacy(),
            rates: Rates::default(),
            financial: FinancialContext::new(tax("", "VAT", 150.0), None, None),
        },
        "west" => Fixture {
            format: west(),
            rates: Rates::default(),
            financial: defaults(),
        },
        "westTax" => Fixture {
            format: west(),
            rates: Rates::default(),
            financial: FinancialContext::new(tax("GB", "VAT", 15.0), None, None),
        },
        "incomeRates" => Fixture {
            format: NumberFormat::legacy(),
            rates: rates_with(Some(0.9)),
            financial: FinancialContext::new(TaxPreferences::defaults(), income(), None),
        },
        "incomeEmptyRates" => Fixture {
            format: NumberFormat::legacy(),
            rates: rates_with(None),
            financial: FinancialContext::new(TaxPreferences::defaults(), income(), None),
        },
        "cpi" => Fixture {
            format: NumberFormat::legacy(),
            rates: Rates::default(),
            financial: FinancialContext::new(TaxPreferences::defaults(), None, cpi()),
        },
        "catalogs" => Fixture {
            format: NumberFormat::legacy(),
            rates: Rates::default(),
            financial: FinancialContext::new(TaxPreferences::defaults(), income(), cpi()),
        },
        other => panic!("unknown finance context {other}"),
    }
}

fn fraction_text(fraction: Option<numlex_core::number::Rational>) -> String {
    fraction.map_or(String::new(), |f| format!(" {}/{}", f.numerator, f.denominator))
}

fn result_text(answer: Option<&Answer>) -> String {
    match answer {
        None => "nil".into(),
        Some(Answer::Number { value, unit, kind, fraction }) => format!(
            "number {} {} {}{}",
            shortest(*value),
            unit.as_deref().unwrap_or("-"),
            kind_text(*kind),
            fraction_text(*fraction)
        ),
        Some(Answer::Variable { name, value, kind, fraction }) => format!(
            "variable {name}: {} {}{}",
            shortest(*value),
            kind_text(*kind),
            fraction_text(*fraction)
        ),
        Some(Answer::Integer { value, radix }) => format!("int {value} {radix}"),
        Some(Answer::IntegerVariable { name, value, radix }) => {
            format!("varint {name}: {value} {radix}")
        }
        Some(Answer::Money { value, code }) => format!("money {} {code}", shortest(*value)),
        Some(Answer::Date { date, show_year }) => {
            format!("date {}-{}-{} {show_year}", date.year, date.month, date.day)
        }
        Some(Answer::Boolean(value)) => value.to_string(),
        Some(Answer::Location { name, country, coordinate }) => format!(
            "location {name} {} {} {}",
            country.as_deref().unwrap_or("-"),
            shortest(coordinate.latitude),
            shortest(coordinate.longitude)
        ),
        Some(Answer::Dms(parts)) => format!(
            "dms {} {} {} {}",
            parts.degrees, parts.minutes, shortest(parts.seconds), parts.negative
        ),
        Some(Answer::Error(message)) => format!("error {message}"),
        _ => "other".into(),
    }
}

fn kind_text(kind: NumericKind) -> &'static str {
    match kind {
        NumericKind::Plain => "plain",
        NumericKind::Percent => "percent",
        NumericKind::Fraction => "fraction",
        NumericKind::Multiplier => "multiplier",
        NumericKind::Duration => "duration",
        NumericKind::Timespan => "timespan",
        NumericKind::TimecodeSeconds => "timecodeSeconds",
    }
}

fn unescape(text: &str) -> String {
    text.replace("\\n", "\n").replace("\\t", "\t")
}

pub fn compare(recorded: &str) {
    let units = UnitContext::default();
    let rows: Vec<&str> = recorded.lines().filter(|row| !row.is_empty()).collect();
    assert!(rows.len() > 100, "the recorded finance corpus is missing");
    let mut mismatches = Vec::new();
    for row in rows {
        let fields: Vec<&str> = row.split('\t').collect();
        let [key, input, expected_result, expected_shown, expected_copy] = fields[..] else {
            panic!("bad finance row {row:?}");
        };
        let fixture = fixture(key);
        let context = Context {
            format: &fixture.format,
            units: &units,
            rates: &fixture.rates,
            financial: Some(&fixture.financial),
            temporal: None,
            today: Date::new(2026, 3, 15),
            random: None,
            local_units: None,
            decimal_places: 10,
            weather: None,
            geo: None,
        };
        let line = unescape(input);
        let mut names = Names::default();
        let answer = line::evaluate(&line, &mut names, &context);
        let got_result = result_text(answer.as_ref());
        if got_result != expected_result {
            mismatches.push(format!(
                "{key} {line:?}: result swift {expected_result:?}, rust {got_result:?}"
            ));
            continue;
        }
        // Generic errors are quiet rows in this Rust shell; the visible
        // text of error rows belongs to the UI step. Compare non-error
        // presentation exactly.
        if !matches!(answer, Some(Answer::Error(_))) {
            let line_result = answer.clone().map(LineResult::Answer);
            let shown = line_result
                .as_ref()
                .and_then(|result| display::row(result, 10, &fixture.format))
                .unwrap_or_else(|| "-".into());
            let copy = line_result
                .as_ref()
                .and_then(|result| display::full(result, 10, &fixture.format))
                .unwrap_or_else(|| "-".into());
            if shown != *expected_shown {
                mismatches.push(format!(
                    "{key} {line:?}: shown swift {expected_shown:?}, rust {shown:?}"
                ));
            }
            if copy != *expected_copy {
                mismatches.push(format!(
                    "{key} {line:?}: copy swift {expected_copy:?}, rust {copy:?}"
                ));
            }
        } else if expected_shown != "-" && expected_shown != "Rates unavailable" {
            mismatches.push(format!(
                "{key} {line:?}: unexpected displayed error {expected_shown:?}"
            ));
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} finance answers differ:\n{}",
        mismatches.len(),
        mismatches.iter().take(80).cloned().collect::<Vec<_>>().join("\n")
    );
}
