use crate::units::Fixture as Units;
use numlex_core::answer::Answer;
use numlex_core::dates::Date;
use numlex_core::format::shortest;
use numlex_core::line::{self, Context};
use numlex_core::mixed::UnitSystem;
use numlex_core::names::{Names, Value};
use numlex_core::number::{NumericKind, Rational};
use numlex_core::random::RandomContext;
use numlex_core::region::NumberFormat;
use numlex_core::units::{Presentation, Quantity};
use std::rc::Rc;

pub struct Fixture {
    units: Units,
    empty: Names,
    names: Names,
}

/// Must match `namesOfEveryKind` in tools/golden/lines.swift.
fn names(units: &Units) -> Names {
    let scalar = |value, kind, fraction| Value::Scalar { value, kind, fraction };
    let money = |value, code: &str| Value::Money { value, code: code.into() };
    let quantity = |value, unit, presentation| {
        let unit = units.units.resolve_label(unit).expect(unit);
        Value::Quantity(Quantity { value, unit, presentation })
    };
    let third = 1.0 / 3.0;
    let mut names = Names::default();
    names.set_constant("TAX", scalar(0.2, NumericKind::Percent, None));
    for (name, value) in [
        ("price", Value::plain(10.0)),
        ("a", Value::plain(3.0)),
        ("rate", scalar(0.1, NumericKind::Percent, None)),
        ("ratio", scalar(1.5, NumericKind::Multiplier, None)),
        ("third part", scalar(third, NumericKind::Fraction, Rational::from_f64(third))),
        ("zero", Value::plain(0.0)),
        ("flag", Value::Bool(true)),
        ("is open", Value::Bool(false)),
        ("rent", money(1200.0, "USD")),
        ("euros", money(50.0, "EUR")),
        ("net pay", money(3000.0, "USD")),
        ("unit price", Value::plain(2.5)),
        ("dist", quantity(5.0, "km", Presentation::Standard)),
        ("my speed", quantity(60.0, "km/h", Presentation::Standard)),
        ("time", quantity(1.5, "h", Presentation::Duration)),
        ("mask", Value::Integer { value: 255, radix: 16 }),
        ("off", Value::plain(7.0)),
        ("цена", Value::plain(99.0)),
    ] {
        names.set(name, value);
    }
    names
}

fn number(value: f64, kind: NumericKind, fraction: Option<Rational>) -> String {
    let fraction = fraction.map_or(String::new(), |f| format!(" {}/{}", f.numerator, f.denominator));
    format!("{} {}{fraction}", shortest(value), crate::kind(kind))
}

fn answer_text(answer: Option<Answer>) -> String {
    match answer {
        None => "nil".into(),
        Some(Answer::Number { value, unit, kind, fraction }) => {
            let rest = number(value, kind, fraction);
            let (value, rest) = rest.split_once(' ').unwrap();
            format!("{value} {} {rest}", unit.as_deref().unwrap_or("-"))
        }
        Some(Answer::Variable { name, value, kind, fraction }) => {
            format!("{name}: {}", number(value, kind, fraction))
        }
        Some(Answer::Integer { value, radix }) => format!("int {value} {radix}"),
        Some(Answer::IntegerVariable { name, value, radix }) => format!("{name}: int {value} {radix}"),
        Some(Answer::Money { value, code }) => format!("money {} {code}", shortest(value)),
        Some(Answer::Date { date, show_year }) => {
            format!("date {}-{}-{} {show_year}", date.year, date.month, date.day)
        }
        Some(Answer::Boolean(b)) => b.to_string(),

        Some(Answer::Clock { hour, minute, second, has_seconds, day_offset }) => {
            format!("clock {hour}:{minute}:{second} {has_seconds} {day_offset}")
        }
        Some(Answer::Laptime { seconds }) => format!("laptime {}", shortest(seconds)),
        Some(Answer::DateTime { year, month, day, hour, minute, second, has_seconds, utc_offset_seconds, iso }) => {
            format!("datetime {year}-{month}-{day} {hour}:{minute}:{second} {has_seconds} {utc_offset_seconds} {iso}")
        }
        Some(Answer::Timestamp { seconds }) => format!("timestamp {}", shortest(seconds)),
        Some(Answer::Timecode { frames, fps }) => format!("timecode {frames} {fps}"),
        Some(Answer::FrameCount { frames }) => format!("frames {frames}"),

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
    }
}

fn value_text(value: &Value) -> String {
    match value {
        Value::Scalar { value, kind, fraction } => number(*value, *kind, *fraction),
        Value::Money { value, code } => format!("money {} {code}", shortest(*value)),
        Value::Bool(b) => b.to_string(),
        Value::Quantity(q) => {
            let presentation = format!("{:?}", q.presentation).to_lowercase();
            format!("{} {} {presentation}", shortest(q.value), q.unit.label)
        }
        Value::Integer { value, radix } => format!("int {value} {radix}"),
    }
}

impl Fixture {
    pub fn new() -> Self {
        let units = Units::new();
        Fixture { empty: Names::default(), names: names(&units), units }
    }

    pub fn answer(&self, sheet: &str, format: &NumberFormat, input: &str) -> String {
        let before = if sheet == "names" { &self.names } else { &self.empty };
        let random = RandomContext::with_draw(None, Rc::default(), Box::new(|low, high| high.min(low + 2)));
        let context = Context {
            format,
            units: &self.units.units,
            rates: &self.units.rates,
            financial: None,
            today: Date::new(2026, 3, 15),
            random: Some(&random),
            local_units: match sheet {
                "metric" => Some(UnitSystem::Metric),
                "us" => Some(UnitSystem::Us),
                "uk" => Some(UnitSystem::Uk),
                _ => None,
            },
            decimal_places: 2,
            temporal: None,
            weather: None,
            geo: None,

        };
        let mut after = before.clone();
        let mut text = vec![answer_text(line::evaluate(input, &mut after, &context))];
        for (i, entry) in after.entries().iter().enumerate() {
            let is_same = |old: &numlex_core::names::Entry| old.value == entry.value && old.name == entry.name;
            if !before.entries().get(i).is_some_and(is_same) {
                text.push(format!("{} = {}", entry.name, value_text(&entry.value)));
            }
        }
        text.join(" ; ")
    }
}
