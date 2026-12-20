//! What a sheet looks like: shown answers, copied answers, colors, the sum.

use numlex_core::dates::Date;
use numlex_core::format::shortest;
use numlex_core::highlight::{self, Role};
use numlex_core::line::Context;
use numlex_core::random::RandomContext;
use numlex_core::sheet::LineResult;
use numlex_core::{display, reference};
use std::rc::Rc;

fn role(role: Role) -> &'static str {
    match role {
        Role::Number => "number",
        Role::Operator => "operatorGlyph",
        Role::Variable => "variable",
        Role::Unit => "conversion",
        Role::Specifier => "specifier",
        Role::Money => "moneyMarker",
        Role::HeadingMarker => "hashMarker",
        Role::Heading => "hashBody",
        Role::Label => "label",
        Role::TagMarker => "tagMarker",
        Role::Tag => "tagBody",
        Role::Divider => "divider",
    }
}

pub fn answer(units: &crate::units::Fixture, recorded: &str) -> String {
    let fields: Vec<&str> = recorded.split('\t').collect();
    let [_, _, format, profile, content, references] = fields[..] else {
        panic!("bad sheet row {recorded:?}");
    };
    let format = crate::format_named(format);
    let content = crate::sheets::unescape(content);
    let random =
        RandomContext::with_draw(None, Rc::default(), Box::new(|low, high| high.min(low + 2)));
    let context = Context {
        format: &format,
        units: &units.units,
        rates: &units.rates,
        financial: None,
        today: Date::new(2026, 3, 15),
        random: Some(&random),
        local_units: None,
        decimal_places: 2,
        temporal: None,

        weather: None,
        geo: None,

    };
    let ids: Vec<String> = (0..content.split('\n').count()).map(crate::sheets::line_uuid).collect();
    let references = crate::sheets::parse_refs(references, &ids);
    let mut names = crate::sheets::seeded(profile);
    let sheet = reference::resolve(&content, &ids, &references, &mut names, &context);
    let colors = highlight::spans(&content, &mut crate::sheets::seeded(profile), &Context { random: None, ..context });
    let mut rows: Vec<String> = Vec::new();
    for (line, spans) in sheet.lines.iter().zip(colors) {
        let broken = match &line.result {
            LineResult::BrokenToken { line } => Some(format!("Line {line}")),
            _ => None,
        };
        let shown = |text: Option<String>| text.or(broken.clone()).unwrap_or("-".into());
        let spans: Vec<String> = spans
            .iter()
            .map(|s| format!("{} {}+{}", role(s.role), s.range.start, s.range.len()))
            .collect();
        rows.push(format!(
            "{} | {} | {}",
            shown(display::row(&line.result, 4, &format)),
            shown(display::full(&line.result, 4, &format)),
            spans.join(", ")
        ));
    }
    let amounts: Vec<f64> = sheet.lines.iter().filter_map(display::amount).collect();
    rows.push(format!("total {}", display::sum(&amounts).map_or("-".into(), shortest)));
    rows.join("\n")
}
