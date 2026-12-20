//! Compares this engine with answers recorded from the Swift app.
//! Every row is `api <tab> format <tab> input <tab> answer`. The repository
//! holds samples; `NUMLEX_GOLDEN=<dir>` checks full recordings instead.

#[path = "golden/lines.rs"]
mod lines;
#[path = "golden/finance.rs"]
mod finance;
#[path = "golden/sheets.rs"]
mod sheets;
#[path = "golden/typing.rs"]
mod typing;
#[path = "golden/units.rs"]
mod units;
#[path = "golden/view.rs"]
mod view;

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

/// Recorded rows: `api, format, input, answer`. `NUMLEX_SHOW` sets how many
/// differences to print.
fn compare(recorded: &str, answer: impl Fn(&str, &NumberFormat, &str) -> String + Sync) {
    let check = |row: &&str| {
        let fields: Vec<&str> = row.split('\t').collect();
        let [api, format, input, expected] = fields[..] else { panic!("bad row {row:?}") };
        let got = answer(api, &format_named(format), &unescape(input)).replace('\t', "\\t");
        (got != expected).then(|| format!("{api} {format} {input:?}: swift {expected:?}, rust {got:?}"))
    };
    let rows: Vec<&str> = recorded.lines().collect();
    assert!(rows.len() > 1000, "the recorded corpus is missing");
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mismatches: Vec<String> = std::thread::scope(|scope| {
        let parts: Vec<_> = rows
            .chunks(rows.len().div_ceil(threads))
            .map(|part| scope.spawn(move || part.iter().filter_map(check).collect::<Vec<_>>()))
            .collect();
        parts.into_iter().flat_map(|part| part.join().unwrap()).collect()
    });
    let shown = std::env::var("NUMLEX_SHOW").map_or(60, |n| n.parse().unwrap());
    let list = mismatches.iter().take(shown).cloned().collect::<Vec<_>>().join("\n");
    assert!(mismatches.is_empty(), "{} of {} answers differ:\n{list}", mismatches.len(), rows.len());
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

#[test]
fn lines_match_swift() {
    let sheets = lines::Fixture::new();
    let recorded = recording("lines.tsv", include_str!("golden/lines.tsv"));
    compare(&recorded, |sheet, format, input| sheets.answer(sheet, format, input));
}

#[test]
fn finance_matches_swift() {
    let recorded = std::env::var("NUMLEX_GOLDEN")
        .ok()
        .and_then(|dir| std::fs::read_to_string(format!("{dir}/finance.tsv")).ok())
        .unwrap_or_else(|| include_str!("golden/finance.tsv").to_owned());
    finance::compare(&recorded);
}

#[test]
fn sheets_match_swift() {
    let recorded = recording("sheets.tsv", include_str!("golden/sheets.tsv"));
    let fixture = sheets::Fixture::new();
    sheets::compare(&recorded, |sheet| fixture.answer(sheet));
}

#[test]
fn views_match_swift() {
    let units = units::Fixture::new();
    let recorded = recording("view.tsv", include_str!("golden/view.tsv"));
    sheets::compare(&recorded, |sheet| view::answer(&units, sheet));
}

#[test]
fn typing_matches_swift() {
    let units = numlex_core::units::UnitContext::default();
    let recorded = recording("typing.tsv", include_str!("golden/typing.tsv"));
    compare(&recorded, |_, format, input| typing::typed(format, input, &units));
}

#[test]
fn notations_match_swift() {
    let recorded = recording("notations.tsv", include_str!("golden/notations.tsv"));
    compare(&recorded, typing::notation);
}
