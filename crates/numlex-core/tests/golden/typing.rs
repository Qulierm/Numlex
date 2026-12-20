//! Lines as the Swift app rewrites them while they are typed, and notations.

use numlex_core::dates::Date;
use numlex_core::line::Context;
use numlex_core::names::Names;
use numlex_core::pattern::Pattern;
use numlex_core::presentation::{Notation, Presentation};
use numlex_core::rates::Rates;
use numlex_core::region::NumberFormat;
use numlex_core::typing::{format_line, Typing};
use numlex_core::units::UnitContext;

const ALL: Typing = Typing {
    pad_operators: true,
    replace_asterisk: true,
    replace_backtick: true,
    quick_operators: true,
    group_numbers: true,
};

pub fn typed(format: &NumberFormat, input: &str, units: &UnitContext) -> String {
    let context = Context {
        format,
        units,
        rates: &Rates::default(),
        financial: None,
        today: Date::new(2026, 3, 15),
        random: None,
        local_units: None,
        decimal_places: 7,
        temporal: None,

        weather: None,
        geo: None,

    };
    format_line(input, &ALL, &Names::default(), &context).unwrap_or_else(|| "-".into())
}

pub fn notation(api: &str, format: &NumberFormat, input: &str) -> String {
    let (notation, places) = if let Some(pattern) = api.strip_prefix("pattern ") {
        let Some(pattern) = Pattern::parse(pattern) else { return "invalid".into() };
        (Notation::Custom(Box::new(pattern)), 2)
    } else if let Some(most) = api.strip_prefix("fraction") {
        (Notation::Fraction { max_denominator: most.parse().expect(api) }, 2)
    } else {
        let (name, places) = api.split_at(api.len() - 1);
        let notation = match name {
            "decimal" => Notation::Decimal,
            "scientific" => Notation::Scientific,
            "engineering" => Notation::Engineering,
            _ => panic!("unknown notation {api}"),
        };
        (notation, places.parse().expect(api))
    };
    Presentation { notation, ..Default::default() }.number(input.parse().expect(input), places, format)
}
