//! Compares this engine with answers recorded from the Swift app.
//! Every row is `api <tab> format <tab> input <tab> answer`. The repository
//! holds samples; `NUMLEX_GOLDEN=<dir>` checks full recordings instead.

#[path = "golden/units.rs"]
mod units;

use numlex_core::format::{display_value, shortest};
use numlex_core::normalize::normalize;
use numlex_core::number::NumericKind;
use numlex_core::parser::{evaluate, evaluate_operand, evaluate_typed, Scalar, Variables};
use numlex_core::region::{NumberFormat, NumberRegion, RegionalPreferences};

fn format_named(name: &str) -> NumberFormat {
    let resolve = |region, compact| {
        let prefs = RegionalPreferences { region, use_compact_notation: compact, ..Default::default() };
        NumberFormat::resolve(Some(&prefs), (".", ","))
    };
    match name {
        "legacy" => NumberFormat::legacy(),
        "na" => resolve(NumberRegion::NorthAmerica, true),
        "west" => resolve(NumberRegion::WesternEurope, false),
        "east" => resolve(NumberRegion::EasternEurope, true),
        _ => panic!("unknown format {name}"),
    }
}

fn kind(k: NumericKind) -> &'static str {
    match k {
        NumericKind::Plain => "plain",
        NumericKind::Percent => "percent",
        NumericKind::Fraction => "fraction",
        NumericKind::Multiplier => "multiplier",
        NumericKind::Duration => "duration",
        NumericKind::Timespan => "timespan",
        NumericKind::TimecodeSeconds => "timecodeSeconds",
    }
}

fn unescape(s: &str) -> String {
    s.replace("\\t", "\t")
}

fn answer(api: &str, format: &NumberFormat, input: &str, vars: &Variables) -> String {
    let error = |e: numlex_core::parser::ParseError| format!("error {e}");
    match api {
        "normalize" => normalize(input, format),
        "numeric" => evaluate(input, vars, format, None)
            .map_or_else(error, |(v, k)| format!("{} {}", shortest(v), kind(k))),
        "typed" => evaluate_typed(input, vars, format, None).map_or_else(error, |v| match v {
            Scalar::Number(v, k) => format!("{} {}", shortest(v), kind(k)),
            Scalar::Bool(b) => b.to_string(),
        }),
        "operand" => evaluate_operand(input, vars, format).map_or_else(error, |(v, k, shape)| {
            format!("{} {} {}", shortest(v), kind(k), format!("{shape:?}").to_lowercase())
        }),
        _ => {
            let places = api.strip_prefix("display").and_then(|p| p.parse().ok()).expect(api);
            display_value(input.parse().expect(input), places, format)
        }
    }
}

/// Recorded rows: `api, format, input, answer`.
fn compare(recorded: &str, answer: impl Fn(&str, &NumberFormat, &str) -> String) {
    let mut mismatches = Vec::new();
    let mut total = 0;
    for row in recorded.lines() {
        let fields: Vec<&str> = row.split('\t').collect();
        let [api, format, input, expected] = fields[..] else { panic!("bad row {row:?}") };
        total += 1;
        let got = answer(api, &format_named(format), &unescape(input)).replace('\t', "\\t");
        if got != expected {
            mismatches.push(format!("{api} {format} {input:?}: swift {expected:?}, rust {got:?}"));
        }
    }
    assert!(total > 1000, "the recorded corpus is missing");
    assert!(
        mismatches.is_empty(),
        "{} of {total} answers differ:\n{}",
        mismatches.len(),
        mismatches.iter().take(60).cloned().collect::<Vec<_>>().join("\n")
    );
}

/// `NUMLEX_GOLDEN=<dir>` holds full recordings to use instead of the samples.
fn recording(name: &str, sample: &str) -> String {
    match std::env::var("NUMLEX_GOLDEN") {
        Ok(dir) => std::fs::read_to_string(format!("{dir}/{name}")).expect(name),
        Err(_) => sample.to_owned(),
    }
}

#[test]
fn expressions_match_swift() {
    let vars: Variables = [
        ("price", Scalar::plain(10.0)),
        ("a", Scalar::plain(3.0)),
        ("rate", Scalar::Number(0.1, NumericKind::Percent)),
        ("flag", Scalar::Bool(true)),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), value))
    .collect();
    let recorded = recording("expressions.tsv", include_str!("golden/expressions.tsv"));
    compare(&recorded, |api, format, input| answer(api, format, input, &vars));
}

#[test]
fn units_match_swift() {
    let units = units::Fixture::new();
    let recorded = recording("units.tsv", include_str!("golden/units.tsv"));
    compare(&recorded, |api, format, input| units.answer(api, format, input));
}
