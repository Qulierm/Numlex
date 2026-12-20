//! A sheet as the window draws it.

use crate::store::Sheet;
use numlex_core::answer::Answer;
use numlex_core::dates::Date;
use numlex_core::display;
use numlex_core::highlight::{self, Role};
use numlex_core::line::Context;
use numlex_core::names::Names;
use numlex_core::random::{RandomContext, RandomSampleStore};
use numlex_core::rates::Rates;
use numlex_core::reference::{self, AnswerReference, TokenState};
use numlex_core::region::{NumberFormat, NumberRegion, RegionalPreferences};
use numlex_core::sheet::{LineResult, SheetLineMetadata};
use numlex_core::units::UnitContext;
use numlex_core::REFERENCE;
use serde::{Deserialize, Serialize};
use std::rc::Rc;

/// What the numbers look like, and what only the window knows: the local date
/// and the separators of the system.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Environment {
    /// Year, month, day.
    pub today: (i64, i64, i64),
    pub decimal_separator: String,
    pub grouping_separator: String,
    pub region: Region,
    pub decimal_places: usize,
    pub show_thousands: bool,
    pub compact: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Region {
    /// `1,234.5`, as in sheets made before regions existed.
    Standard,
    System,
    NorthAmerica,
    WesternEurope,
    EasternEurope,
}

#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub rows: Vec<Row>,
    pub links: Vec<Shown>,
    pub sum: Option<String>,
    /// The first calculation, as a name for a sheet without one.
    pub title: Option<String>,
}

#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The answer in full where the row shows it shortened.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<Note>,
    pub is_total: bool,
    pub is_divider: bool,
    /// Whether other lines can link to this answer.
    pub is_linkable: bool,
    /// Whether an operator on the next line continues from this answer.
    pub is_amount: bool,
    /// Role, start, end.
    pub spans: Vec<(&'static str, usize, usize)>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Note {
    RatesUnavailable,
    /// The line only holds a link whose source is gone.
    Broken { line: usize },
}

/// What a link shows.
#[derive(Debug, PartialEq, Serialize)]
pub struct Shown {
    pub location: usize,
    /// `None` when the link is broken.
    pub text: Option<String>,
    /// The line it pointed at.
    pub line: usize,
}

pub fn view(
    sheet: &Sheet,
    environment: &Environment,
    rates: &Rates,
    samples: &Rc<RandomSampleStore>,
) -> View {
    let format = environment.format();
    let units = UnitContext::default();
    let random = RandomContext::new(Some(&sheet.id), samples.clone());
    let (year, month, day) = environment.today;
    let context = Context {
        format: &format,
        units: &units,
        rates,
        today: Date::new(year, month, day),
        random: Some(&random),
        local_units: None,
        decimal_places: environment.decimal_places,
    };
    let references: Vec<AnswerReference> = sheet
        .links
        .iter()
        .map(|link| AnswerReference {
            source_line_id: link.source.clone(),
            label_line: link.label_line,
            location: link.location,
        })
        .collect();
    let resolved = reference::resolve(
        &sheet.content,
        &sheet.line_ids,
        &references,
        &mut Names::default(),
        &context,
    );
    let spans = highlight::spans(&sheet.content, &mut Names::default(), &context);
    let places = environment.decimal_places;

    let rows: Vec<Row> = resolved
        .lines
        .iter()
        .zip(spans)
        .map(|(line, spans)| {
            let text = display::row(&line.result, places, &format);
            let copy = display::full(&line.result, places, &format).filter(|copy| Some(copy) != text.as_ref());
            Row {
                copy,
                note: note(&line.result),
                is_total: line.is_total,
                is_divider: line.metadata == SheetLineMetadata::Divider,
                is_amount: is_amount(&line.result) && !line.is_dynamic,
                is_linkable: is_linkable(&line.result) && !line.is_dynamic,
                spans: spans.iter().map(|s| (role(s.role), s.range.start, s.range.end)).collect(),
                text,
            }
        })
        .collect();

    let label = |location: usize| sheet.links.iter().find(|l| l.location == location).map_or(0, |l| l.label_line);
    let links: Vec<Shown> = resolved
        .tokens
        .into_iter()
        .map(|token| {
            let location = token.location;
            let (text, line) = match token.state {
                TokenState::Active { display, .. }
                | TokenState::ActiveKinded { display, .. }
                | TokenState::ActiveBool { display, .. }
                | TokenState::ActiveInteger { display, .. } => (Some(display), label(location)),
                TokenState::Broken { line } => (None, line),
            };
            Shown { location, text, line }
        })
        .collect();

    let calculation = resolved.lines.iter().position(|line| {
        matches!(
            line.result,
            LineResult::Answer(
                Answer::Number { .. } | Answer::Variable { .. } | Answer::Money { .. } | Answer::Date { .. }
            )
        )
    });
    View {
        rows,
        sum: display::sum(&resolved.lines)
            .map(|sum| numlex_core::format::display_value(sum, places, &format)),
        title: calculation.map(|index| title(&sheet.content, index, &links)),
        links,
    }
}

fn note(result: &LineResult) -> Option<Note> {
    match result {
        LineResult::BrokenToken { line } => Some(Note::Broken { line: *line }),
        LineResult::Answer(Answer::Error(message)) if message == "Rates unavailable" => {
            Some(Note::RatesUnavailable)
        }
        _ => None,
    }
}

fn is_amount(result: &LineResult) -> bool {
    match result {
        LineResult::Answer(
            Answer::Number { value, .. } | Answer::Variable { value, .. } | Answer::Money { value, .. },
        ) => value.is_finite(),
        LineResult::Answer(Answer::Integer { .. } | Answer::IntegerVariable { .. }) => true,
        _ => false,
    }
}

fn is_linkable(result: &LineResult) -> bool {
    is_amount(result) || matches!(result, LineResult::Answer(Answer::Boolean(_)))
}

/// The line on one row of the sidebar, with its links written out.
fn title(content: &str, index: usize, links: &[Shown]) -> String {
    const LONGEST: usize = 28;
    let before = content.split('\n').take(index).flat_map(str::chars).filter(|c| *c == REFERENCE).count();
    let mut links = links.iter().skip(before);
    let mut text = String::new();
    for c in content.split('\n').nth(index).unwrap_or_default().chars() {
        match c {
            REFERENCE => text += links.next().and_then(|link| link.text.as_deref()).unwrap_or("…"),
            c => text.push(c),
        }
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= LONGEST {
        return text;
    }
    text.chars().take(LONGEST - 1).chain(['…']).collect()
}

fn role(role: Role) -> &'static str {
    match role {
        Role::Number => "number",
        Role::Operator => "operator",
        Role::Variable => "variable",
        Role::Unit => "unit",
        Role::Specifier => "specifier",
        Role::Money => "money",
        Role::HeadingMarker => "heading-marker",
        Role::Heading => "heading",
        Role::Label => "label",
        Role::TagMarker => "tag-marker",
        Role::Tag => "tag",
        Role::Divider => "divider",
    }
}

impl Environment {
    fn format(&self) -> NumberFormat {
        let region = match self.region {
            Region::Standard => return NumberFormat {
                display_grouping: self.show_thousands,
                compact_notation: self.compact,
                ..NumberFormat::legacy()
            },
            Region::System => NumberRegion::System,
            Region::NorthAmerica => NumberRegion::NorthAmerica,
            Region::WesternEurope => NumberRegion::WesternEurope,
            Region::EasternEurope => NumberRegion::EasternEurope,
        };
        let preferences = RegionalPreferences {
            region,
            convert_foreign_on_paste: false,
            show_thousands_separator: self.show_thousands,
            use_compact_notation: self.compact,
        };
        let system = (self.decimal_separator.as_str(), self.grouping_separator.as_str());
        NumberFormat::resolve(Some(&preferences), system)
    }
}
