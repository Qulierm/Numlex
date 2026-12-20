use numlex_core::answer::Answer;
use numlex_core::convert;
use numlex_core::currency;
use numlex_core::format::shortest;
use numlex_core::rates::Rates;
use numlex_core::region::NumberFormat;
use numlex_core::units::custom::{self, CustomUnitRow, CustomUnitStatus};
use numlex_core::units::{catalog, Quantity, QuantityError, Unit, UnitContext, UnitKind};
use std::ops::Range;

/// Must match `customRows` in tools/golden/units.swift.
#[rustfmt::skip]
const ROWS: &[(&str, &str)] = &[
    ("apple", "new unit"), ("crate", "12 apple"), ("Sprint", "2 weeks"), ("epic", "3 sprint"),
    ("loopa", "2 loopb"), ("loopb", "2 loopa"), ("meter", "2 m"), ("dup", "1 m"), ("DUP", "1 m"),
    ("bad1", "1 m"), ("half", "0.5"), ("thing", "1,000 kg"), ("", ""), ("only", ""),
    ("ghost", "3 nothings"), ("big one", "1.5 km/h"), ("price", "1 m"), ("temp", "2 celsius"),
    ("mixnum", "1,0.5 m"), ("zero", "0 m"),
];

pub struct Fixture {
    pub rates: Rates,
    custom: Vec<(CustomUnitStatus, Option<Unit>)>,
    pub units: UnitContext,
}

fn lower_first(text: String) -> String {
    let (first, rest) = text.split_at(1);
    first.to_lowercase() + rest
}

fn unit(unit: Option<Unit>) -> String {
    let Some(u) = unit else { return "nil".into() };
    let kind = match u.kind {
        UnitKind::Factor(..) => "factor".into(),
        UnitKind::Temperature(t) => lower_first(format!("{t:?}")),
        UnitKind::Currency(code) => code.into(),
        UnitKind::Fuel { factor, reciprocal } => format!("fuel {} {reciprocal}", shortest(factor)),
    };
    let name = u.axis.map_or(u.name.clone(), |axis| format!("axis{axis}"));
    let d = u.dims();
    let family = lower_first(format!("{:?}", u.family));
    let dims = format!("{},{},{},{},{}", d.l, d.m, d.t, d.a, d.i);
    format!("{}|{name}|{family}|{dims}|{}|{kind}", u.label, shortest(u.to_base()))
}

fn quantity(answer: Result<Quantity, QuantityError>) -> String {
    match answer {
        Ok(q) => format!("{}|{}", shortest(q.value), unit(Some(q.unit))),
        Err(error) => lower_first(format!("{error:?}")),
    }
}

fn line(answer: Option<Answer>) -> String {
    match answer {
        None => "nil".into(),
        Some(Answer::Number { value, unit, .. }) => {
            format!("{} {}", shortest(value), unit.as_deref().unwrap_or("-"))
        }
        Some(Answer::Error(message)) => format!("error {message}"),
        Some(other) => panic!("a conversion answered {other:?}"),
    }
}

fn utf16(text: &str, range: Range<usize>) -> String {
    let length = |s: &str| s.encode_utf16().count();
    format!("{}+{}", length(&text[..range.start]), length(&text[range]))
}

impl Fixture {
    pub fn new() -> Self {
        let rates = [
            ("USD", 1.0), ("EUR", 0.9), ("RUB", 90.0), ("GBP", 0.8), ("JPY", 150.5), ("CUP", 24.0), ("KZT", 470.0),
        ];
        let rows: Vec<CustomUnitRow> = ROWS
            .iter()
            .enumerate()
            .map(|(i, (name, definition))| CustomUnitRow {
                id: i.to_string(),
                name: name.to_string(),
                definition: definition.to_string(),
            })
            .collect();
        let (custom, units) = custom::resolve(&rows, &["price"]);
        let rates = rates.into_iter().map(|(code, rate)| (code.to_owned(), rate)).collect();
        Fixture { rates: Rates { base: "USD".into(), rates }, custom, units }
    }

    pub fn answer(&self, api: &str, format: &NumberFormat, input: &str) -> String {
        let fields: Vec<&str> = input.split(';').collect();
        let label = |text: &str| match text {
            "" => Quantity::plain(0.0).unit,
            _ => self.units.resolve_label(text).expect(text),
        };
        let number = |text: &str| text.parse::<f64>().expect(text);
        let pair = || {
            (Quantity::new(number(fields[0]), label(fields[1])), Quantity::new(number(fields[2]), label(fields[3])))
        };
        match api {
            "custom" => {
                let (status, resolved) = self.custom[number(input) as usize].clone();
                format!("{} {}", lower_first(format!("{status:?}")), unit(resolved))
            }
            "unit" => unit(self.units.resolve_expression(input)),
            "label" => unit(self.units.resolve_label(input)),
            "token" => unit(catalog::resolve_token(input)),
            "power" => {
                let q = Quantity::new(number(fields[0]), label(fields[1]));
                quantity(q.power(fields[2].parse().expect(input)))
            }
            "add" | "sub" => {
                let (a, b) = pair();
                quantity(a.add(&b, api == "sub"))
            }
            "mul" => quantity(pair().0.multiply(&pair().1)),
            "div" => quantity(pair().0.divide(&pair().1)),
            "convert" => {
                let q = Quantity::new(number(fields[0]), label(fields[1]));
                quantity(q.converted(&label(fields[2]), &self.rates))
            }
            "linked" => {
                let carried = Some(fields[1]).filter(|u| !u.is_empty());
                let value = number(fields[0]);
                line(convert::evaluate_linked(fields[2], value, carried, &self.rates, format, &self.units))
            }
            "line" => line(convert::evaluate(input, &self.rates, format, &self.units)),
            "shape" => {
                let Some(s) = convert::shape(input, format) else { return "nil".into() };
                let text = |r: Option<Range<usize>>| r.map_or("-".into(), |r| utf16(input, r));
                [s.symbol, Some(s.number), s.from, Some(s.to)].map(text).join(" ")
            }
            "mentions" => {
                let at = |i: usize| input[..i].encode_utf16().count();
                let found = currency::mentions(input).into_iter().map(|m| {
                    let start = at(currency::amount_start(input, m.amount_end));
                    let range = utf16(input, m.range);
                    let (symbol, before, end) = (m.is_symbol, m.before_amount, at(m.amount_end));
                    format!("{} {range} {symbol} {before} {end} {start}", m.code)
                });
                found.collect::<Vec<_>>().join(", ")
            }
            "money" => currency::format_money(number(fields[0]), fields[1]),
            _ => panic!("unknown api {api}"),
        }
    }
}
