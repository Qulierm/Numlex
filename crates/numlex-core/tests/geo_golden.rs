//! Compares weather, geography, DMS and their highlighting with answers
//! recorded from Swift 5.0.1 using fixed injected snapshots.

use numlex_core::answer::Answer;
use numlex_core::dates::Date;
use numlex_core::display;
use numlex_core::format::shortest;
use numlex_core::geo::{GeoContext, GeoSnapshot};
use numlex_core::line::Context;
use numlex_core::names::Names;
use numlex_core::number::NumericKind;
use numlex_core::rates::Rates;
use numlex_core::region::{NumberFormat, NumberRegion, RegionalPreferences};
use numlex_core::sheet::LineResult;
use numlex_core::units::UnitContext;
use numlex_core::weather::{WeatherContext, WeatherSnapshot};

fn west() -> NumberFormat {
    let prefs = RegionalPreferences { region: NumberRegion::WesternEurope, ..Default::default() };
    NumberFormat::resolve(Some(&prefs), (".", ","))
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

fn result_text(result: &LineResult) -> String {
    match result {
        LineResult::Blank => "blank".into(),
        LineResult::Skip => "skip".into(),
        LineResult::Title(t) => format!("title {t}"),
        LineResult::BrokenToken { line } => format!("broken {line}"),
        LineResult::Answer(answer) => match answer {
            Answer::Number { value, unit, kind, fraction } => format!(
                "number {} {} {}{}",
                shortest(*value),
                unit.as_deref().unwrap_or("-"),
                kind_text(*kind),
                fraction.map_or(String::new(), |f| format!(" {}/{}", f.numerator, f.denominator))
            ),
            Answer::Variable { name, value, kind, .. } => {
                format!("variable {name}: {} {}", shortest(*value), kind_text(*kind))
            }
            Answer::Money { value, code } => format!("money {} {code}", shortest(*value)),
            Answer::Date { date, show_year } => format!(
                "date {}-{}-{} {show_year}",
                date.year, date.month, date.day
            ),
            Answer::Boolean(b) => format!("bool {b}"),
            Answer::Error(message) => format!("error {message}"),
            Answer::Location { name, country, coordinate } => format!(
                "location {name} {} {} {}",
                country.as_deref().unwrap_or("-"),
                shortest(coordinate.latitude),
                shortest(coordinate.longitude)
            ),
            Answer::Dms(parts) => format!(
                "dms {} {} {} {}",
                parts.degrees,
                parts.minutes,
                shortest(parts.seconds),
                parts.negative
            ),
            Answer::Integer { value, radix } => format!("int {value} {radix}"),
            Answer::IntegerVariable { name, value, radix } => {
                format!("varint {name}: {value} {radix}")
            }
            _ => "other".into(),
        },
    }
}

#[test]
fn compare_oracle() {
    let text = include_str!("golden/geo_weather.tsv");
    let weather = WeatherContext {
        snapshots: [(
            "london".to_string(),
            WeatherSnapshot::new(
                "london".into(), "London".into(), "London".into(),
                Some("United Kingdom".into()), 51.5074, -0.1278, 18.5, 1_700_000_000.0,
                Some(17.25), Some(25.1), Some(12.4),
            ),
        )]
        .into_iter()
        .collect(),
        ..WeatherContext::default()
    };
    let geo = GeoContext {
        snapshots: [
            (
                "london".to_string(),
                GeoSnapshot::new(
                    "london".into(), "London".into(), "London".into(),
                    Some("United Kingdom".into()), 51.5074, -0.1278, 1_700_000_000.0,
                ),
            ),
            (
                "paris".to_string(),
                GeoSnapshot::new(
                    "paris".into(), "Paris".into(), "Paris".into(),
                    Some("France".into()), 48.8566, 2.3522, 1_700_000_000.0,
                ),
            ),
        ]
        .into_iter()
        .collect(),
        ..GeoContext::default()
    };
    let west_format = west();
    let legacy = NumberFormat::legacy();
    let units = UnitContext::default();
    let rates = Rates::default();
    let mut diffs = 0;
    let mut shown = 0;
    for row in text.lines() {
        let fields: Vec<&str> = row.split('\t').collect();
        let [name, line, expected_result, expected_text] = fields[..] else { panic!("row {row:?}") };
        let (format, w, g) = match name {
            "ready" => (&legacy, Some(&weather), Some(&geo)),
            "empty" => (&legacy, None, None),
            "west" => (&west_format, Some(&weather), Some(&geo)),
            _ => panic!("context {name}"),
        };
        let context = Context {
            format,
            units: &units,
            rates: &rates,
            financial: None,
            today: Date::new(2026, 3, 15),
            random: None,
            local_units: None,
            decimal_places: 6,
            temporal: None,
            weather: w,
            geo: g,
        };
        let rows = numlex_core::sheet::evaluate(line, &mut Names::default(), &context);
        let result = rows.first().map_or(LineResult::Blank, |row| row.result.clone());
        let got_result = result_text(&result);
        let got_text = display::full(&result, 6, format).unwrap_or_else(|| "nil".into());
        if got_result != expected_result || got_text != expected_text {
            diffs += 1;
            if shown < 60 {
                shown += 1;
                println!("{name} {line:?}\n  swift result={expected_result:?} text={expected_text:?}\n  rust  result={got_result:?} text={got_text:?}");
            }
        }
    }
    assert_eq!(diffs, 0, "{diffs} oracle rows differ");
}

#[test]
fn compare_span_oracle() {
    let text = include_str!("golden/geo_spans.tsv");
    let weather = WeatherContext {
        snapshots: [(
            "london".to_string(),
            WeatherSnapshot::new(
                "london".into(), "London".into(), "London".into(),
                Some("United Kingdom".into()), 51.5074, -0.1278, 18.5, 1_700_000_000.0,
                Some(17.25), Some(25.1), Some(12.4),
            ),
        )]
        .into_iter()
        .collect(),
        ..WeatherContext::default()
    };
    let geo = GeoContext {
        snapshots: [
            (
                "london".to_string(),
                GeoSnapshot::new(
                    "london".into(), "London".into(), "London".into(),
                    Some("United Kingdom".into()), 51.5074, -0.1278, 1_700_000_000.0,
                ),
            ),
            (
                "paris".to_string(),
                GeoSnapshot::new(
                    "paris".into(), "Paris".into(), "Paris".into(),
                    Some("France".into()), 48.8566, 2.3522, 1_700_000_000.0,
                ),
            ),
        ]
        .into_iter()
        .collect(),
        ..GeoContext::default()
    };
    let west_format = west();
    let legacy = NumberFormat::legacy();
    let units = UnitContext::default();
    let rates = Rates::default();
    let role_text = |role: numlex_core::highlight::Role| match role {
        numlex_core::highlight::Role::Number => "number",
        numlex_core::highlight::Role::Operator => "operatorGlyph",
        numlex_core::highlight::Role::Variable => "variable",
        numlex_core::highlight::Role::Unit => "conversion",
        numlex_core::highlight::Role::Specifier => "specifier",
        numlex_core::highlight::Role::Money => "moneyMarker",
        numlex_core::highlight::Role::HeadingMarker => "hashMarker",
        numlex_core::highlight::Role::Heading => "hashBody",
        numlex_core::highlight::Role::Label => "label",
        numlex_core::highlight::Role::TagMarker => "tagMarker",
        numlex_core::highlight::Role::Tag => "tagBody",
        numlex_core::highlight::Role::Divider => "divider",
    };
    let mut diffs = 0;
    let mut shown = 0;
    for row in text.lines() {
        let fields: Vec<&str> = row.split('\t').collect();
        let [name, line, expected] = fields[..] else { panic!("row {row:?}") };
        let (format, w, g) = match name {
            "ready" => (&legacy, Some(&weather), Some(&geo)),
            "empty" => (&legacy, None, None),
            "west" => (&west_format, Some(&weather), Some(&geo)),
            _ => panic!("context {name}"),
        };
        let context = Context {
            format,
            units: &units,
            rates: &rates,
            financial: None,
            today: Date::new(2026, 3, 15),
            random: None,
            local_units: None,
            decimal_places: 6,
            temporal: None,
            weather: w,
            geo: g,
        };
        let spans = numlex_core::highlight::spans(line, &mut Names::default(), &context);
        let got = spans[0]
            .iter()
            .map(|s| format!("{} {}+{}", role_text(s.role), s.range.start, s.range.len()))
            .collect::<Vec<_>>()
            .join(", ");
        if got != expected {
            diffs += 1;
            if shown < 80 {
                shown += 1;
                println!("{name} {line:?}\n  swift: {expected}\n  rust : {got}");
            }
        }
    }
    assert_eq!(diffs, 0, "{diffs} oracle span rows differ");
}
