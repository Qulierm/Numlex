//! Replays temporal answers recorded from Numlex 5.0.1.
//! Rows: config JSON, input, display text, result summary.

use numlex_core::answer::Answer;
use numlex_core::dates::Date;
use numlex_core::display;
use numlex_core::format::shortest;
use numlex_core::line::{self, Context};
use numlex_core::names::Names;
use numlex_core::number::NumericKind;
use numlex_core::presentation::{Notation, Presentation};
use numlex_core::rates::Rates;
use numlex_core::region::{NumberFormat, NumberRegion, RegionalPreferences};
use numlex_core::sheet::LineResult;
use numlex_core::temporal::{CustomTimeZone, TemporalContext, TemporalPreferences, Zone};
use numlex_core::units::UnitContext;

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn first_char(text: &str) -> char {
    text.chars().next().unwrap_or(',')
}

fn locale_clock_24(locale: &str) -> bool {
    let prefix = locale.split(['_', '-']).next().unwrap_or("");
    matches!(
        prefix.to_ascii_lowercase().as_str(),
        "fr" | "de" | "ru" | "es" | "it" | "pt" | "nl" | "pl" | "sv" | "nb" | "fi" | "cs"
            | "sk" | "uk" | "tr" | "ja" | "zh" | "ko" | "hu" | "ro" | "bg" | "el" | "da"
    )
}

fn locale_region(locale: &str) -> Option<String> {
    locale.split(['_', '-']).nth(1).map(str::to_uppercase)
}

struct Fixture {
    format: NumberFormat,
    temporal: TemporalContext,
    notation: Option<Notation>,
}

fn fixture(config: &str) -> Fixture {
    let value: serde_json::Value = serde_json::from_str(config).expect(config);
    let format_name = value.get("format").and_then(|v| v.as_str()).unwrap_or("legacy");
    let format = match format_name {
        "legacy" => NumberFormat::legacy(),
        "na" | "west" | "east" => {
            let region = match format_name {
                "na" => NumberRegion::NorthAmerica,
                "west" => NumberRegion::WesternEurope,
                _ => NumberRegion::EasternEurope,
            };
            let prefs = RegionalPreferences {
                region,
                use_compact_notation: format_name != "west",
                ..Default::default()
            };
            NumberFormat::resolve(Some(&prefs), (".", ","))
        }
        _ => {
            let locale = value.get("locale").and_then(|v| v.as_str()).unwrap_or("en_US");
            let decimal = value.get("decimal").and_then(|v| v.as_str()).unwrap_or(".");
            let grouping = value.get("grouping").and_then(|v| v.as_str()).unwrap_or(",");
            let display_grouping =
                value.get("displayGrouping").and_then(|v| v.as_bool()).unwrap_or(true);
            let compact = value.get("compact").and_then(|v| v.as_bool()).unwrap_or(false);
            let legacy = value.get("legacy").and_then(|v| v.as_bool()).unwrap_or(false);
            let clock = if legacy {
                numlex_core::temporal::ClockStyle::TwelveHour
            } else if locale_clock_24(locale) {
                numlex_core::temporal::ClockStyle::TwentyFourHour
            } else {
                numlex_core::temporal::ClockStyle::TwelveHour
            };
            NumberFormat {
                decimal_separator: first_char(decimal),
                grouping_separator: first_char(grouping),
                input_grouping: Vec::new(),
                display_grouping,
                compact_notation: compact,
                convert_foreign_on_paste: false,
                legacy,
                region: None,
                clock_style: clock,
            }
        }
    };
    let zone_name = value.get("zone").and_then(|v| v.as_str()).unwrap_or("UTC");
    let zone = Zone::from_identifier(zone_name).expect(zone_name);
    let now_seconds = value.get("now").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let now = numlex_core::temporal::context::utc_from_seconds(now_seconds).expect("now");
    let mut custom = Vec::new();
    if let Some(items) = value.get("custom").and_then(|v| v.as_array()) {
        for item in items {
            custom.push(CustomTimeZone::new(
                item.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                item.get("identifier").and_then(|v| v.as_str()).unwrap_or(""),
            ));
        }
    }
    let hours = value.get("hours").and_then(|v| v.as_f64()).unwrap_or(8.0);
    let holiday_region =
        value.get("holidayRegion").and_then(|v| v.as_str()).unwrap_or("automatic");
    let preferences = TemporalPreferences::new(hours, holiday_region, custom);
    let locale_region = if format_name == "legacy" || !matches!(format_name, "na" | "west" | "east") {
        if matches!(format_name, "na" | "west" | "east") || format_name == "legacy" {
            format.locale_region().map(str::to_owned)
        } else {
            let locale = value.get("locale").and_then(|v| v.as_str()).unwrap_or("en_US");
            locale_region(locale)
        }
    } else {
        format.locale_region().map(str::to_owned)
    };
    let temporal = TemporalContext::new(
        now,
        zone,
        format.clock_style(),
        numlex_core::temporal::AppLanguage::En,
        preferences,
        locale_region,
    );
    let notation = value
        .get("notation")
        .and_then(|v| v.as_str())
        .and_then(|name| match name {
            "automatic" => Some(Notation::Automatic),
            "decimal" => Some(Notation::Decimal),
            "scientific" => Some(Notation::Scientific),
            "engineering" => Some(Notation::Engineering),
            "timespan" => Some(Notation::Timespan),
            _ => None,
        });
    Fixture { format, temporal, notation }
}

fn kind_name(kind: NumericKind) -> &'static str {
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

fn summary(answer: Option<&Answer>) -> String {
    match answer {
        None => "nil".into(),
        Some(Answer::Error(message)) => format!("error:{message}"),
        Some(Answer::Clock { hour, minute, second, has_seconds, day_offset }) => {
            format!("clock:{hour}:{minute}:{second}:{has_seconds}:{day_offset}")
        }
        Some(Answer::Laptime { .. }) => "laptime".into(),
        Some(Answer::DateTime {
            year,
            month,
            day,
            hour,
            minute,
            second,
            has_seconds,
            utc_offset_seconds,
            iso,
        }) => format!(
            "dateTime:{year}-{month}-{day}:{hour}:{minute}:{second}:{has_seconds}:{utc_offset_seconds}:{iso}"
        ),
        Some(Answer::Timestamp { .. }) => "timestamp".into(),
        Some(Answer::Timecode { frames, fps }) => format!("timecode:{frames}:{fps}"),
        Some(Answer::FrameCount { frames }) => format!("frameCount:{frames}"),
        Some(Answer::Number { unit, kind, .. }) => {
            format!("number:{}:{}", unit.as_deref().unwrap_or("-"), kind_name(*kind))
        }
        Some(Answer::Money { code, .. }) => format!("money:{code}"),
        Some(Answer::Date { date, show_year }) => {
            format!("date:{}-{}-{}:{show_year}", date.year, date.month, date.day)
        }
        Some(Answer::Variable { .. }) => "variable".into(),
        Some(Answer::Integer { value, radix }) => format!("integer:{value}:{radix}"),
        Some(Answer::IntegerVariable { .. }) => "variableInt".into(),
        Some(Answer::Boolean(b)) => format!("boolean:{b}"),
        _ => "other".into(),
    }
}

fn display_text(fixture: &Fixture, answer: Option<&Answer>) -> String {
    let result = match answer {
        Some(answer) => LineResult::Answer(answer.clone()),
        None => return "nil".into(),
    };
    let text = match &fixture.notation {
        Some(notation) => {
            let presentation = Presentation { notation: notation.clone(), ..Default::default() };
            presentation.row(&result, 10, &fixture.format)
        }
        None => display::row(&result, 10, &fixture.format),
    };
    text.unwrap_or_else(|| "nil".into())
}

#[test]
fn temporal_answers_match_swift() {
    let recorded = include_str!("golden/temporal.tsv");
    let mut failures = Vec::new();
    let mut count = 0usize;
    for row in recorded.lines() {
        if row.is_empty() {
            continue;
        }
        let fields: Vec<&str> = row.split('\t').collect();
        assert_eq!(fields.len(), 4, "bad row {row:?}");
        let config = fields[0];
        let input = unescape(fields[1]);
        let expected_display = unescape(fields[2]);
        let expected_summary = unescape(fields[3]);
        let fixture = fixture(config);
        let units = UnitContext::default();
        let rates = Rates::default();
        let context = Context {
            format: &fixture.format,
            units: &units,
            rates: &rates,
            financial: None,
            today: {
                let (year, month, day) = fixture.temporal.today_local();
                Date::new(year, month, day)
            },
            random: None,
            local_units: None,
            decimal_places: 10,
            temporal: Some(&fixture.temporal),
            weather: None,
            geo: None,
        };
        let mut names = Names::default();
        let answer = line::evaluate(&input, &mut names, &context);
        let got_display = display_text(&fixture, answer.as_ref());
        let got_summary = summary(answer.as_ref());
        count += 1;
        if got_display != expected_display || got_summary != expected_summary {
            failures.push(format!(
                "{input:?} [{config}]\n  swift display {expected_display:?} summary {expected_summary:?}\n  rust  display {got_display:?} summary {got_summary:?}"
            ));
        }
    }
    assert!(count > 250, "golden file too small: {count}");
    if !failures.is_empty() {
        let shown = failures.iter().take(40).cloned().collect::<Vec<_>>().join("\n");
        panic!("{} of {} temporal answers differ:\n{shown}", failures.len(), count);
    }
}

// Keep the helper referenced when tests compile without the golden file.
#[allow(dead_code)]
fn _shortest(value: f64) -> String {
    shortest(value)
}
