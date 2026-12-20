use crate::units::Fixture as Units;
use numlex_core::answer::Answer;
use numlex_core::dates::Date;
use numlex_core::format::shortest;
use numlex_core::line::Context;
use numlex_core::mixed::UnitSystem;
use numlex_core::names::{Names, Value};
use numlex_core::number::{NumericKind, Rational};
use numlex_core::random::RandomContext;
use numlex_core::reference::{self, AnswerReference, TokenState};
use numlex_core::region::NumberFormat;
use numlex_core::sheet::{self, LineResult, SheetLine, SheetLineMetadata};
use numlex_core::REFERENCE;
use std::rc::Rc;

pub struct Fixture {
    units: Units,
}

pub fn unescape(text: &str) -> String {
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

fn kind(kind: NumericKind) -> &'static str {
    crate::kind(kind)
}

fn fraction(f: Option<Rational>) -> String {
    f.map_or(String::new(), |f| {
        format!(" {}/{}", f.numerator, f.denominator)
    })
}

fn answer_text(answer: &Answer) -> String {
    match answer {
        Answer::Number {
            value,
            unit,
            kind: k,
            fraction: f,
        } => {
            format!(
                "number {} {} {}{}",
                shortest(*value),
                unit.as_deref().unwrap_or("-"),
                kind(*k),
                fraction(*f)
            )
        }
        Answer::Variable {
            name,
            value,
            kind: k,
            fraction: f,
        } => {
            format!(
                "variable {name}: {} {}{}",
                shortest(*value),
                kind(*k),
                fraction(*f)
            )
        }
        Answer::Integer { value, radix } => format!("int {value} {radix}"),
        Answer::IntegerVariable { name, value, radix } => format!("varint {name}: {value} {radix}"),
        Answer::Money { value, code } => format!("money {} {code}", shortest(*value)),
        Answer::Date { date, show_year } => {
            format!("date {}-{}-{} {show_year}", date.year, date.month, date.day)
        }
        Answer::Boolean(b) => format!("bool {b}"),

        Answer::Clock { hour, minute, second, has_seconds, day_offset } => {
            format!("clock {hour}:{minute}:{second} {has_seconds} {day_offset}")
        }
        Answer::Laptime { seconds } => format!("laptime {}", shortest(*seconds)),
        Answer::DateTime { year, month, day, hour, minute, second, has_seconds, utc_offset_seconds, iso } => {
            format!("datetime {year}-{month}-{day} {hour}:{minute}:{second} {has_seconds} {utc_offset_seconds} {iso}")
        }
        Answer::Timestamp { seconds } => format!("timestamp {}", shortest(*seconds)),
        Answer::Timecode { frames, fps } => format!("timecode {frames} {fps}"),
        Answer::FrameCount { frames } => format!("frames {frames}"),

        Answer::Location { name, country, coordinate } => format!(
            "location {name} {} {} {}",
            country.as_deref().unwrap_or("-"),
            shortest(coordinate.latitude),
            shortest(coordinate.longitude)
        ),
        Answer::Dms(parts) => format!(
            "dms {} {} {} {}",
            parts.degrees, parts.minutes, shortest(parts.seconds), parts.negative
        ),

        Answer::Error(message) => format!("error {message}"),
    }
}

fn result_text(result: &LineResult) -> String {
    match result {
        LineResult::Blank => "blank".into(),
        LineResult::Skip => "skip".into(),
        LineResult::Title(title) => format!("title {title}"),
        LineResult::BrokenToken { line } => format!("broken {line}"),
        LineResult::Answer(answer) => answer_text(answer),
    }
}

fn meta_text(meta: SheetLineMetadata) -> &'static str {
    match meta {
        SheetLineMetadata::Ordinary => "ordinary",
        SheetLineMetadata::LegacyTotal => "legacyTotal",
        SheetLineMetadata::Subtotal => "subtotal",
        SheetLineMetadata::GrandTotal => "grandTotal",
        SheetLineMetadata::TagAggregate => "tagAggregate",
        SheetLineMetadata::Divider => "divider",
        SheetLineMetadata::Dynamic => "dynamic",
    }
}

fn line_text(line: &SheetLine) -> String {
    format!(
        "{} total={} meta={} dyn={}",
        result_text(&line.result),
        usize::from(line.is_total),
        meta_text(line.metadata),
        usize::from(line.is_dynamic)
    )
}

fn token_text(location: usize, state: &TokenState) -> String {
    let body = match state {
        TokenState::Active {
            value,
            unit,
            display,
        } => {
            format!(
                "active {} {} {}",
                shortest(*value),
                unit.as_deref().unwrap_or("-"),
                display
            )
        }
        TokenState::ActiveKinded {
            value,
            unit,
            kind: k,
            fraction: f,
            display,
        } => format!(
            "kinded {} {} {}{} {}",
            shortest(*value),
            unit.as_deref().unwrap_or("-"),
            kind(*k),
            fraction(*f),
            display
        ),
        TokenState::ActiveBool { value, display } => format!("bool {value} {display}"),
        TokenState::ActiveInteger {
            value,
            radix,
            display,
        } => {
            format!("int {value} {radix} {display}")
        }
        TokenState::ActiveCoordinate {
            coordinate,
            place_name,
            country,
            display,
        } => format!(
            "coord {} {} {} {} {}",
            place_name,
            country.as_deref().unwrap_or("-"),
            shortest(coordinate.latitude),
            shortest(coordinate.longitude),
            display
        ),
        TokenState::Broken { line } => format!("broken {line}"),
    };
    format!("{location} {body}")
}

pub fn seeded(profile: &str) -> Names {
    let mut names = Names::default();
    if profile == "constants" {
        names.set_constant("TAX", Value::plain(0.2));
        names.set_constant("total", Value::plain(7.0));
        names.set_constant("subtotal", Value::plain(5.0));
        names.set_constant("grand total", Value::plain(3.0));
    }
    names
}

fn local_units(profile: &str) -> Option<UnitSystem> {
    match profile {
        "metric" => Some(UnitSystem::Metric),
        "us" => Some(UnitSystem::Us),
        "uk" => Some(UnitSystem::Uk),
        _ => None,
    }
}

pub fn line_uuid(index: usize) -> String {
    format!("A0000000-0000-4000-8000-{index:012}")
}

pub fn parse_refs(raw: &str, ids: &[String]) -> Vec<AnswerReference> {
    if raw.is_empty() {
        return Vec::new();
    }
    raw.split(';')
        .filter_map(|part| {
            let fields: Vec<i64> = part.split(',').filter_map(|n| n.parse().ok()).collect();
            if fields.len() != 3 {
                return None;
            }
            let source_line_id = if fields[0] >= 0 {
                ids.get(fields[0] as usize).cloned()
            } else {
                None
            }
            .unwrap_or_else(|| "FFFFFFFF-FFFF-4FFF-8FFF-FFFFFFFFFFFF".into());
            Some(AnswerReference {
                source_line_id,
                label_line: fields[1].max(0) as usize,
                location: fields[2].max(0) as usize,
            })
        })
        .collect()
}

impl Fixture {
    pub fn new() -> Self {
        Fixture {
            units: Units::new(),
        }
    }

    pub fn answer(&self, recorded: &str) -> String {
        let fields: Vec<&str> = recorded.split('\t').collect();
        let [_, mode, format, profile, content, raw_refs] = fields[..] else {
            panic!("bad sheet row {recorded:?}");
        };
        let format: NumberFormat = crate::format_named(format);
        let content = unescape(content);
        let random =
            RandomContext::with_draw(None, Rc::default(), Box::new(|low, high| high.min(low + 2)));
        let context = Context {
            format: &format,
            units: &self.units.units,
            rates: &self.units.rates,
            financial: None,
            today: Date::new(2026, 3, 15),
            random: Some(&random),
            local_units: local_units(profile),
            decimal_places: 2,
            temporal: None,
            weather: None,
            geo: None,

        };
        let mut names = seeded(profile);
        match mode {
            "eval" => {
                let rows = sheet::evaluate(&content, &mut names, &context);
                rows.iter()
                    .enumerate()
                    .map(|(i, row)| format!("L{i} {}", line_text(row)))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            "resolve" => {
                let count = content.split('\n').count();
                let ids: Vec<String> = (0..count).map(line_uuid).collect();
                let refs = parse_refs(raw_refs, &ids);
                let resolved = reference::resolve(&content, &ids, &refs, &mut names, &context);
                let mut out: Vec<String> = resolved
                    .lines
                    .iter()
                    .map(|row| format!("L{} {}", row.source_line_index, line_text(row)))
                    .collect();
                out.extend(
                    resolved
                        .tokens
                        .iter()
                        .map(|t| format!("T{}", token_text(t.location, &t.state))),
                );
                let _ = REFERENCE;
                out.join("\n")
            }
            other => panic!("unknown sheet mode {other}"),
        }
    }
}

/// Recorded rows: `name, mode, format, profile, content, refs, expected`.
pub fn compare(recorded: &str, answer: impl Fn(&str) -> String) {
    let mut failures = Vec::new();
    let mut count = 0usize;
    for row in recorded.lines() {
        let Some((input, expected)) = row.rsplit_once('\t') else {
            panic!("bad row {row:?}")
        };
        let expected = unescape(expected);
        let got = answer(input);
        count += 1;
        if got != expected {
            let sw: Vec<&str> = expected.split('\n').collect();
            let rs: Vec<&str> = got.split('\n').collect();
            let first = sw
                .iter()
                .zip(rs.iter())
                .position(|(a, b)| a != b)
                .unwrap_or(sw.len().min(rs.len()));
            failures.push(format!(
                "{}: {:?} line {first}: swift {:?}, rust {:?} (lines {} vs {})",
                input.split('\t').take(4).collect::<Vec<_>>().join(" "),
                input.split('\t').nth(4).and_then(|text| text.split("\\n").nth(first)),
                sw.get(first),
                rs.get(first),
                sw.len(),
                rs.len()
            ));
        }
    }
    assert!(count > 100, "the recorded sheet corpus is missing");
    let shown = std::env::var("NUMLEX_SHOW").map_or(40, |n| n.parse().unwrap());
    let list = failures
        .iter()
        .take(shown)
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        failures.is_empty(),
        "{} of {count} sheets differ:\n{list}",
        failures.len()
    );
}
