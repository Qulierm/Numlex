//! A sheet as the window draws it.

use crate::environment::{Environment, Statistic};
use crate::store::{Link, Sheet};
use numlex_core::answer::Answer;
use numlex_core::display;
use numlex_core::geo::GeoContext;
use numlex_core::highlight::{self, Role};
use numlex_core::random::{RandomContext, RandomSampleStore};
use numlex_core::rates::Rates;
use numlex_core::reference::{self, AnswerReference, TokenState};
use numlex_core::sheet::{LineResult, SheetLine, SheetLineMetadata};
use numlex_core::statistics;
use numlex_core::typing::{self, Edit};
use numlex_core::weather::WeatherContext;
use numlex_core::REFERENCE;
use serde::Serialize;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub rows: Vec<Row>,
    pub links: Vec<Shown>,
    /// The statistic under the answers.
    pub total: Option<String>,
    /// With fewer decimals, where there is no room for all.
    pub short_total: Option<String>,
    /// The first calculation, as a name for a sheet without one.
    pub title: Option<String>,
    /// Changes that format the lines just typed.
    pub edits: Vec<Change>,
    /// Variable uses and the first declaration each one points at.
    pub variable_links: Vec<VariableLink>,
    /// Weather lookups this sheet needs, with staleness for the app's fetcher.
    pub weather_queries: Vec<QueryNeed>,
    /// Place lookups this sheet needs, with staleness for the app's fetcher.
    pub geo_queries: Vec<QueryNeed>,
}

/// One provider lookup the window can fetch for the current sheet.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryNeed {
    /// Canonical key (weather: place; geography: bare place key).
    pub key: String,
    /// Human display place, used for the provider query.
    pub display: String,
    /// The geocoding URL (the forecast URL is built from its result).
    pub geocode_url: String,
    /// Missing cache or older than the cache TTL.
    pub stale: bool,
}

/// UTF-16 ranges in the whole sheet.
#[derive(Debug, PartialEq, Serialize)]
pub struct VariableLink {
    pub usage: [usize; 2],
    pub definition: [usize; 2],
}

/// Positions count UTF-16 units of the text as it was sent.
#[derive(Debug, PartialEq, Serialize)]
pub struct Change {
    pub from: usize,
    pub to: usize,
    pub insert: String,
}

#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The answer in full where the row shows it shortened.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
    /// The same with fewer decimals, where there is no room for all.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short: Option<String>,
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
    /// A subtotal row.
    pub is_subtotal: bool,
    /// A grand-total row.
    pub is_grand_total: bool,
    /// The ungrouped literal of a subtotal or grand total, for converting the
    /// command row to a normal line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub literal: Option<String>,
    /// The row's highlight color, when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlight: Option<String>,
    /// Whether the answer menu offers decimal places and notations.
    pub allows_precision: bool,
    pub allows_notation: bool,
    pub allows_fraction: bool,
    pub allows_custom: bool,
    /// This line's own format override, when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub override_decimal_places: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub override_notation: Option<String>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Note {
    RatesUnavailable,
    /// The line is a weather query whose provider lookup failed with no cache.
    WeatherUnavailable,
    /// The line is a place query whose geocoder failed with no cache.
    LocationUnavailable,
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

/// The lines whose answers change between two regional number formats.
pub fn region_examples(
    sheet: &str,
    content: &str,
    line_ids: &[String],
    links: &[Link],
    old: &Environment,
    new: &Environment,
    rates: &Rates,
    samples: &Rc<RandomSampleStore>,
    weather: &WeatherContext,
    geo: &GeoContext,
) -> Vec<String> {
    let old_prepared = old.prepare(rates);
    let new_prepared = new.prepare(rates);
    let random = RandomContext::new(Some(sheet), samples.clone());
    let references: Vec<AnswerReference> = links
        .iter()
        .map(|link| AnswerReference {
            source_line_id: link.source.clone(),
            label_line: link.label_line,
            location: link.location,
        })
        .collect();
    let mut old_names = old_prepared.names.clone();
    let before = reference::resolve(
        content,
        line_ids,
        &references,
        &mut old_names,
        &old_prepared.context_with(Some(&random), Some(weather), Some(geo)),
    );
    let mut new_names = new_prepared.names.clone();
    let after = reference::resolve(
        content,
        line_ids,
        &references,
        &mut new_names,
        &new_prepared.context_with(Some(&random), Some(weather), Some(geo)),
    );
    let lines: Vec<&str> = content.split('\n').collect();
    let mut examples = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let (Some(before_line), Some(after_line)) = (before.lines.get(index), after.lines.get(index))
        else {
            continue;
        };
        if before_line.result == after_line.result {
            continue;
        }
        let source = line.trim();
        if source.is_empty() {
            continue;
        }
        let render = |prepared: &crate::environment::Prepared<'_>, result: &LineResult| {
            prepared
                .presentation
                .full(result, prepared.places(), prepared.format())
                .unwrap_or_else(|| "—".into())
        };
        examples.push(format!(
            "{source}: {} → {}",
            render(&old_prepared, &before_line.result),
            render(&new_prepared, &after_line.result)
        ));
        if examples.len() == 5 {
            break;
        }
    }
    examples
}

/// Answers the sheet and formats its `typed` lines, counted from 0.
pub fn view(
    sheet: &Sheet,
    typed: &[usize],
    environment: &Environment,
    rates: &Rates,
    samples: &Rc<RandomSampleStore>,
    weather: &WeatherContext,
    geo: &GeoContext,
    weather_queries: Vec<QueryNeed>,
    geo_queries: Vec<QueryNeed>,
) -> View {
    let prepared = environment.prepare(rates);
    let random = RandomContext::new(Some(&sheet.id), samples.clone());
    let context = prepared.context_with(Some(&random), Some(weather), Some(geo));
    let (names, presentation, global_places) =
        (&prepared.names, &prepared.presentation, environment.decimal_places);
    let format = context.format;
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
        &mut names.clone(),
        &context,
    );
    let spans: Vec<Vec<highlight::Span>> = highlight::spans(&sheet.content, &mut names.clone(), &context)
        .into_iter()
        .zip(sheet.content.split('\n'))
        .map(|(spans, line)| if line.starts_with('#') { highlight::heading(line) } else { spans })
        .collect();
    let variable_links = variable_links(&sheet.content, &spans);

    let rows: Vec<Row> = resolved
        .lines
        .iter()
        .zip(spans)
        .enumerate()
        .map(|(index, (line, spans))| {
            let id = sheet.line_ids.get(index);
            let answer_format = id.and_then(|id| {
                sheet
                    .answer_display
                    .iter()
                    .find(|format| format.line_id == *id)
            });
            let places = answer_format
                .map(|format| format.decimal_places.clamp(0, 10))
                .unwrap_or(global_places);
            let notation = answer_format
                .and_then(|format| format.notation.as_deref())
                .filter(|notation| {
                    matches!(
                        *notation,
                        "automatic"
                            | "decimal"
                            | "scientific"
                            | "engineering"
                            | "fraction"
                            | "timespan"
                            | "custom"
                    )
                });
            let row_presentation = notation
                .map(|notation| prepared.presentation_with(notation))
                .unwrap_or_else(|| presentation.clone());
            let highlight = sheet
                .line_ids
                .get(index)
                .and_then(|id| sheet.highlights.iter().find(|h| h.line_id == *id))
                .map(|h| h.color.as_str())
                .filter(|color| {
                    matches!(
                        *color,
                        "yellow" | "orange" | "green" | "blue" | "purple" | "pink"
                    )
                })
                .map(str::to_owned);
            let text = row_presentation.row(&line.result, places, format);
            let copy = row_presentation
                .full(&line.result, places, format)
                .filter(|copy| Some(copy) != text.as_ref());
            let short = value(&line.result)
                .filter(|value| keeps_digits(*value))
                .and_then(|_| {
                    row_presentation.row(&line.result, places.min(SHORT_PLACES), format)
                })
                .filter(|short| Some(short) != text.as_ref());
            let is_subtotal = line.metadata == SheetLineMetadata::Subtotal;
            let is_grand_total = line.metadata == SheetLineMetadata::GrandTotal;
            let literal = match &line.result {
                LineResult::Answer(Answer::Number { value, .. })
                    if (is_subtotal || is_grand_total) && value.is_finite() =>
                {
                    let mut text = numlex_core::format::shortest(*value);
                    if format.decimal_separator == ',' {
                        text = text.replace('.', ",");
                    }
                    Some(text)
                }
                _ => None,
            };
            Row {
                copy,
                short,
                note: note(&line.result),
                is_total: line.is_total,
                is_divider: line.metadata == SheetLineMetadata::Divider,
                is_amount: is_amount(&line.result) && !line.is_dynamic,
                is_linkable: is_linkable(&line.result) && !line.is_dynamic,
                spans: spans.iter().map(|s| (role(s.role), s.range.start, s.range.end)).collect(),
                is_subtotal,
                is_grand_total,
                literal,
                highlight,
                allows_precision: allows_precision(&line.result),
                allows_notation: allows_notation(&line.result),
                allows_fraction: allows_fraction(&line.result),
                allows_custom: prepared.custom_pattern_valid(),
                override_decimal_places: answer_format.map(|format| format.decimal_places),
                override_notation: notation.map(str::to_owned),
                text,
            }
        })
        .collect();

    // The engine writes linked answers in the automatic notation.
    let presented = |location: usize| {
        let link = sheet.links.iter().find(|l| l.location == location)?;
        let source = sheet.line_ids.iter().position(|id| *id == link.source)?;
        presentation.full(&resolved.lines.get(source)?.result, global_places, format)
    };
    let label = |location: usize| sheet.links.iter().find(|l| l.location == location).map_or(0, |l| l.label_line);
    let links: Vec<Shown> = resolved
        .tokens
        .iter()
        .map(|token| {
            let location = token.location;
            let (text, line) = match &token.state {
                TokenState::Active { display, .. }
                | TokenState::ActiveKinded { display, .. }
                | TokenState::ActiveBool { display, .. }
                | TokenState::ActiveInteger { display, .. }
                | TokenState::ActiveCoordinate { display, .. } => {
                    let text = if prepared.is_presented { presented(location) } else { None };
                    (Some(text.unwrap_or_else(|| display.clone())), label(location))
                }
                TokenState::Broken { line } => (None, *line),
            };
            Shown { location, text, line }
        })
        .collect();

    let total = statistic(sheet, &resolved.lines, environment);
    let total = |places: usize| match total {
        Some(Value::Count(count)) => Some(count.to_string()),
        Some(Value::Amount(amount)) => {
            let places = if keeps_digits(amount) { places } else { environment.decimal_places };
            Some(presentation.number(amount, places, format))
        }
        None => None,
    };
    View {
        rows,
        total: total(global_places),
        short_total: total(global_places.min(SHORT_PLACES)),
        // Formatting while typing evaluates lines without provider
        // snapshots, exactly like Swift's default-empty weather/geo contexts.
        edits: typing::format_lines(
            &sheet.content,
            typed,
            &environment.typing.into(),
            &mut names.clone(),
            &numlex_core::line::Context { weather: None, geo: None, ..context },
        )
        .into_iter()
        .map(|Edit { from, to, insert }| Change { from, to, insert })
        .collect(),
        title: title(&sheet.content, &links),
        links,
        variable_links,
        weather_queries,
        geo_queries,
    }
}

fn variable_links(content: &str, spans: &[Vec<highlight::Span>]) -> Vec<VariableLink> {
    let mut declared = numlex_core::names::Names::default();
    let mut definitions: HashMap<String, [usize; 2]> = HashMap::new();
    let mut links = Vec::new();
    let mut line_start = 0usize;
    for (i, line) in content.split('\n').enumerate() {
        let line_length = numlex_core::sheet::utf16_len(line);
        let line_spans = spans.get(i).map(Vec::as_slice).unwrap_or(&[]);
        if !line_spans.is_empty() && !line.starts_with('#') {
            for matched in declared.find(line) {
                let key = numlex_core::names::key(&matched.entry.name);
                let Some(&definition) = definitions.get(&key) else { continue };
                let start = numlex_core::sheet::byte_to_utf16(line, matched.range.start);
                let end = numlex_core::sheet::byte_to_utf16(line, matched.range.end);
                let painted = line_spans.iter().any(|span| {
                    span.role == highlight::Role::Variable
                        && span.range.start <= start
                        && span.range.end >= end
                });
                if painted || &line[matched.range.clone()] == matched.entry.name {
                    links.push(VariableLink {
                        usage: [line_start + start, line_start + end],
                        definition,
                    });
                }
            }
            if let Some((lhs, _)) = numlex_core::logic::assignment(line) {
                if let Some(name) = numlex_core::logic::assigned_name(line) {
                    let key = numlex_core::names::key(&name);
                    if !definitions.contains_key(&key) {
                        let trimmed = numlex_core::text::trim(lhs);
                        if !trimmed.is_empty() {
                            let byte = lhs.find(trimmed).unwrap_or(0);
                            let start = numlex_core::sheet::byte_to_utf16(lhs, byte);
                            let end = start + numlex_core::sheet::utf16_len(trimmed);
                            definitions.insert(key, [line_start + start, line_start + end]);
                            declared.set(&name, numlex_core::names::Value::plain(0.0));
                        }
                    }
                }
            }
        }
        line_start += line_length + 1;
    }
    links
}

enum Value {
    Count(usize),
    Amount(f64),
}

fn statistic(sheet: &Sheet, lines: &[SheetLine], environment: &Environment) -> Option<Value> {
    let options = &environment.total;
    let amounts: Vec<f64> = lines
        .iter()
        .zip(&sheet.line_ids)
        .filter(|(line, id)| {
            let is_variable = matches!(
                line.result,
                LineResult::Answer(Answer::Variable { .. } | Answer::IntegerVariable { .. })
            );
            let is_linked = || sheet.links.iter().any(|link| link.source == **id);
            (options.include_variables || !is_variable) && (options.include_linked || !is_linked())
        })
        .filter_map(|(line, _)| display::amount(line))
        .collect();
    match options.statistic {
        Statistic::Count => (!amounts.is_empty()).then_some(Value::Count(amounts.len())),
        Statistic::Sum => display::sum(&amounts).map(Value::Amount),
        Statistic::Average => statistics::average(&amounts).map(Value::Amount),
        Statistic::Median => statistics::median(&amounts).map(Value::Amount),
    }
}

fn is_currency_code(code: &str) -> bool {
    code.len() == 3 && numlex_core::units::CURRENCY_CODES.iter().any(|c| c.eq_ignore_ascii_case(code))
}

/// Whether the answer menu offers per-answer decimal places.
fn allows_precision(result: &LineResult) -> bool {
    match result {
        LineResult::Answer(Answer::Number { unit: Some(code), .. }) if is_currency_code(code) => false,
        LineResult::Answer(Answer::Number { kind, .. }) => matches!(
            kind,
            numlex_core::number::NumericKind::Plain
                | numlex_core::number::NumericKind::Percent
                | numlex_core::number::NumericKind::Multiplier
        ),
        LineResult::Answer(Answer::Variable { kind, .. }) => matches!(
            kind,
            numlex_core::number::NumericKind::Plain
                | numlex_core::number::NumericKind::Percent
                | numlex_core::number::NumericKind::Multiplier
        ),
        _ => false,
    }
}

/// Whether the answer menu offers a number notation.
fn allows_notation(result: &LineResult) -> bool {
    match result {
        LineResult::Answer(Answer::Number { unit, kind, fraction, .. }) => {
            if unit.as_deref().is_some_and(is_currency_code) {
                return true;
            }
            fraction.is_none()
                && matches!(
                    kind,
                    numlex_core::number::NumericKind::Plain
                        | numlex_core::number::NumericKind::Percent
                        | numlex_core::number::NumericKind::Multiplier
                )
        }
        LineResult::Answer(Answer::Variable { kind, fraction, .. }) => {
            fraction.is_none()
                && matches!(
                    kind,
                    numlex_core::number::NumericKind::Plain
                        | numlex_core::number::NumericKind::Percent
                        | numlex_core::number::NumericKind::Multiplier
                )
        }
        LineResult::Answer(Answer::Integer { radix, .. }) => *radix == 10,
        LineResult::Answer(Answer::IntegerVariable { value, radix, .. }) => *radix == 10 || *value < 0,
        LineResult::Answer(Answer::Money { .. }) => true,
        _ => false,
    }
}

/// Whether the notation menu offers the fraction mode.
fn allows_fraction(result: &LineResult) -> bool {
    match result {
        LineResult::Answer(Answer::Number { unit, kind, fraction, .. }) => {
            !unit.as_deref().is_some_and(is_currency_code)
                && fraction.is_none()
                && *kind == numlex_core::number::NumericKind::Plain
        }
        LineResult::Answer(Answer::Variable { kind, fraction, .. }) => {
            fraction.is_none() && *kind == numlex_core::number::NumericKind::Plain
        }
        LineResult::Answer(Answer::Integer { radix, .. }) => *radix == 10,
        LineResult::Answer(Answer::IntegerVariable { value, radix, .. }) => *radix == 10 || *value < 0,
        _ => false,
    }
}

fn note(result: &LineResult) -> Option<Note> {
    match result {
        LineResult::BrokenToken { line } => Some(Note::Broken { line: *line }),
        LineResult::Answer(Answer::Error(message)) if message == "Rates unavailable" => {
            Some(Note::RatesUnavailable)
        }
        LineResult::Answer(Answer::Error(message))
            if message == numlex_core::weather::UNAVAILABLE_MESSAGE =>
        {
            Some(Note::WeatherUnavailable)
        }
        LineResult::Answer(Answer::Error(message))
            if message == numlex_core::geo::UNAVAILABLE_MESSAGE =>
        {
            Some(Note::LocationUnavailable)
        }
        _ => None,
    }
}

const SHORT_PLACES: usize = 2;

/// `0.0000123` would lose all its digits.
fn keeps_digits(value: f64) -> bool {
    value.abs() >= 1.0
}

fn value(result: &LineResult) -> Option<f64> {
    match result {
        LineResult::Answer(
            Answer::Number { value, .. } | Answer::Variable { value, .. } | Answer::Money { value, .. },
        ) => Some(*value),
        _ => None,
    }
}

fn is_amount(result: &LineResult) -> bool {
    value(result).is_some_and(f64::is_finite)
        || matches!(result, LineResult::Answer(Answer::Integer { .. } | Answer::IntegerVariable { .. }))
}

fn is_linkable(result: &LineResult) -> bool {
    is_amount(result) || matches!(result, LineResult::Answer(Answer::Boolean(_)))
}

/// The first line with text, without the marks of a heading or a comment.
fn title_line(content: &str) -> Option<(usize, &str)> {
    content.split('\n').enumerate().find_map(|(index, line)| {
        let line = line.trim();
        let text = line.strip_prefix("//").unwrap_or_else(|| line.trim_start_matches('#')).trim();
        (!text.is_empty() && line != "---").then_some((index, text))
    })
}

/// The name of a sheet in the sidebar: its first line, with links written out.
fn title(content: &str, links: &[Shown]) -> Option<String> {
    const LONGEST: usize = 28;
    let (index, line) = title_line(content)?;
    let before = content.split('\n').take(index).flat_map(str::chars).filter(|c| *c == REFERENCE).count();
    let mut links = links.iter().skip(before);
    let mut text = String::new();
    for c in line.chars() {
        match c {
            REFERENCE => text += links.next().and_then(|link| link.text.as_deref()).unwrap_or("…"),
            c => text.push(c),
        }
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= LONGEST {
        return Some(text);
    }
    Some(text.chars().take(LONGEST - 1).chain(['…']).collect())
}

/// Names the sheets that nobody named, without opening them one by one. A
/// first line with a link has to wait until its answer is known.
pub fn name_sheets(sheets: &mut [Sheet]) {
    for sheet in sheets.iter_mut().filter(|sheet| !sheet.is_title_custom) {
        if title_line(&sheet.content).is_some_and(|(_, line)| !line.contains(REFERENCE)) {
            sheet.title = title(&sheet.content, &[]).unwrap_or_default();
        }
    }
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
