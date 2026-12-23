//! What each piece of a line is, for coloring the editor.

use crate::answer::Answer;
use crate::budget;
use crate::convert;
use crate::currency;
use crate::functions;
use crate::line::{self, Context};
use crate::logic;
use crate::math_phrases;
use crate::mixed::{self, Token};
use crate::names::{self, Names, Value};
use crate::percent;
use crate::phrases;
use crate::region::NumberFormat;
use crate::sheet::{byte_to_utf16, utf16_len, utf16_to_byte, SheetLineAnalysis, SheetLineKind};
use crate::text::{is_space, trim};
use crate::weather;
use fancy_regex::Regex;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Number,
    Operator,
    Variable,
    Unit,
    /// The small words of a phrase: `to`, `of`, `per`.
    Specifier,
    Money,
    HeadingMarker,
    Heading,
    Label,
    TagMarker,
    Tag,
    Divider,
}

/// A colored range, in UTF-16 units of its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub role: Role,
    pub range: Range<usize>,
}

/// Byte ranges while a line is being classified.
type Spans = Vec<(Role, Range<usize>)>;

/// The spans of every line. `names` holds the user's constants.
pub fn spans(content: &str, names: &mut Names, context: &Context) -> Vec<Vec<Span>> {
    content.split('\n').map(|line| line_spans(line, names, context)).collect()
}

fn line_spans(source: &str, names: &mut Names, context: &Context) -> Vec<Span> {
    let analysis = SheetLineAnalysis::parse(source);
    let length = utf16_len(source);
    let found = match analysis.kind {
        SheetLineKind::Blank | SheetLineKind::Comment | SheetLineKind::CommentTitle => vec![],
        SheetLineKind::Divider => {
            let start = source.find('-').unwrap_or(0);
            vec![Span { role: Role::Divider, range: start..start + 3 }]
        }
        SheetLineKind::Heading => heading(source),
        SheetLineKind::TagOnly => tags(&analysis),
        SheetLineKind::TotalCommand | SheetLineKind::Expression => {
            if !budget::accepts(source) {
                return vec![];
            }
            let line = analysis.evaluation_projection.as_str();
            // Swift's classifier returns early for a strict weather query,
            // so a trailing tag on such a line stays unpainted there.
            let weather_line = weather::WeatherQuery::parse(line).is_some();
            let found = if crate::aggregate::parse_tag_aggregate(&analysis).is_some() {
                let end = line.find([' ', '\t']).unwrap_or(line.len());
                let mut found = vec![(Role::Specifier, 0..end)];
                found.extend(specifiers(line));
                found
            } else {
                expression(line, names, context)
            };
            let mut found: Vec<Span> = found
                .into_iter()
                .map(|(role, range)| Span {
                    role,
                    range: byte_to_utf16(line, range.start)..byte_to_utf16(line, range.end),
                })
                .collect();
            if !weather_line {
                found.extend(tags(&analysis));
            }
            found
        }
    };
    without_overlaps(found, length)
}

/// The colors of a line that starts with `#`. Swift's editor draws all of them
/// as headings, also `#food` alone, which the engine reads as a tag.
pub fn heading(source: &str) -> Vec<Span> {
    let body = trim(&source[1..]);
    let start = source.len() - source[1..].trim_start_matches(is_space).len();
    let start = byte_to_utf16(source, start);
    let found = vec![
        Span { role: Role::HeadingMarker, range: 0..start },
        Span { role: Role::Heading, range: start..start + utf16_len(body) },
    ];
    without_overlaps(found, utf16_len(source))
}

fn tags(analysis: &SheetLineAnalysis) -> Vec<Span> {
    let tag = |t: &crate::sheet::LineTag| {
        [
            Span { role: Role::TagMarker, range: t.span.start..t.span.start + 1 },
            Span { role: Role::Tag, range: t.name_span.clone() },
        ]
    };
    analysis.tags.iter().flat_map(tag).collect()
}

fn expression(line: &str, names: &mut Names, context: &Context) -> Spans {
    // A strict weather query paints only its place span with the existing
    // unit role; keywords stay base text and `in` takes the specifier path.
    if let Some(range) = weather::WeatherQuery::place_range_bytes(line) {
        let mut found = vec![(Role::Unit, range)];
        found.extend(specifiers(line));
        return found;
    }
    let answer = line::evaluate(line, names, context);
    let names = &*names;
    let format = context.format;
    let natural = is_natural(line, names);
    let mut found = match &answer {
        None => return label(line),
        Some(Answer::Number { unit: Some(_), .. }) => {
            if phrases::pixels(line, context).is_some() || mixed::has_shape(line, names, context) {
                quantities(line, names, context)
            } else {
                conversion(line, format)
            }
        }
        Some(Answer::Number { .. }) => {
            if natural {
                natural_spans(line, names, format)
            } else if logic::has_boolean_shape(line, names) {
                boolean(line, names, format)
            } else if percent::has_shape(line, names) {
                percentage(line, names, format)
            } else {
                arithmetic(line, names, format)
            }
        }
        Some(Answer::Variable { name, .. }) => {
            if natural || !names::is_simple(name) || names.uses_compound(line) {
                natural_spans(line, names, format)
            } else {
                assignment(line, names, format)
            }
        }
        Some(Answer::Money { .. }) => natural_spans(line, names, format),
        Some(Answer::Integer { .. } | Answer::IntegerVariable { .. }) => {
            arithmetic(line, names, format)
        }
        Some(Answer::Boolean(_)) => boolean(line, names, format),
        Some(Answer::Location { .. } | Answer::Dms(_)) => geo_spans(line, format),
        Some(Answer::Date { .. }) => {
            let mut found = numbers(line, format);
            found.extend(all(r"\b(?:days?|weeks?|months?|years?)\b", line, Role::Unit));
            found
        }
        Some(Answer::Clock { .. } | Answer::Laptime { .. }) => arithmetic(line, names, format),
        Some(Answer::DateTime { .. } | Answer::Timestamp { .. } | Answer::Timecode { .. } | Answer::FrameCount { .. }) => {
            let mut found = numbers(line, format);
            found.extend(all(
                r"\b(?:current|timestamp|iso8601|to|in|date)\b",
                line,
                Role::Unit,
            ));
            found
        }
        Some(Answer::Error(_)) => {
            if natural {
                natural_spans(line, names, format)
            } else {
                broken(line, names, format)
            }
        }
    };
    let has_own = !found.is_empty();
    if let Some(phrase) = math_phrases::rewrite(line, names, format) {
        found.extend(phrase.keywords.into_iter().map(|range| (Role::Specifier, range)));
        found.extend(arithmetic(line, names, format));
    }
    if has_own {
        found.extend(all(r"[+\-−×÷*/=!<>&|]+", line, Role::Operator));
        found.extend(specifiers(line));
    }
    found
}

/// Money, constants and names of several words color like running text.
fn is_natural(line: &str, names: &Names) -> bool {
    let has_money = |text: &str| !currency::marker_ranges(text).is_empty();
    let has_currency = |text: &str| !currency::mentions(text).is_empty();
    if has_money(line) {
        return true;
    }
    if has_currency(line) && convert::shape(trim(line), &NumberFormat::legacy()).is_none() {
        return true;
    }
    if let Some((left, right)) = logic::assignment(line) {
        return names::assignable(left).is_some()
            && (has_money(right) || has_currency(right) || right.contains(['$', '€', '£', '¥', '₽']));
    }
    let found = names.find(line);
    found.iter().any(|m| m.entry.is_constant || !names::is_simple(&m.entry.name))
}

fn natural_spans(line: &str, names: &Names, format: &NumberFormat) -> Spans {
    let mut found = Vec::new();
    if let Some((left, _)) = logic::assignment(line) {
        if names::assignable(left).is_some() {
            let start = left.len() - left.trim_start_matches(' ').len();
            found.push((Role::Variable, start..left.trim_end_matches(' ').len()));
        }
    }
    found.extend(names.find(line).into_iter().map(|m| (Role::Variable, m.range)));
    found.extend(all(&natural_number(format), line, Role::Number));
    found.extend(currency::marker_ranges(line).into_iter().map(|range| (Role::Money, range)));
    found.extend(currency::codes(line).into_iter().map(|m| (Role::Money, m.range)));
    found.extend(all(
        r"\b(?:s|sec|secs|second|seconds|min|mins|minute|minutes|h|hr|hrs|hour|hours|day|days|wk|week|weeks)\b",
        line,
        Role::Unit,
    ));
    found
}

fn conversion(line: &str, format: &NumberFormat) -> Spans {
    let offset = line.len() - line.trim_start_matches([' ', '\t']).len();
    if let Some(shape) = convert::shape(&line[offset..], &NumberFormat::legacy()) {
        let shift = |range: Range<usize>| range.start + offset..range.end + offset;
        let mut found = vec![(Role::Number, shift(shape.number)), (Role::Unit, shift(shape.to))];
        let units = [shape.symbol, shape.from].into_iter().flatten();
        found.extend(units.map(|range| (Role::Unit, shift(range))));
        return found;
    }
    let mut found: Spans = numbers(line, format).into_iter().take(1).collect();
    let start = found.first().map_or(0, |(_, range)| range.end);
    let units = all(WORD, line, Role::Unit);
    found.extend(units.filter(|(_, range)| {
        range.start >= start
            && !["to", "in"].contains(&line[range.clone()].to_lowercase().as_str())
    }));
    found
}

/// Assignments and formulas that do not work out.
fn broken(line: &str, names: &Names, format: &NumberFormat) -> Spans {
    if convert::shape(trim(line), &NumberFormat::legacy()).is_some() {
        return conversion(line, format);
    }
    let target = regex(r"^\s*([\p{L}_]\w*)\s*=")
        .captures(line)
        .ok()
        .flatten()
        .and_then(|captures| captures.get(1).map(|m| m.range()));
    let mut found: Spans = target.into_iter().map(|range| (Role::Variable, range)).collect();
    found.extend(arithmetic(line, names, format));
    found
}

fn arithmetic(line: &str, names: &Names, format: &NumberFormat) -> Spans {
    let mut found = numbers(line, format);
    found.extend(variables(line, names));
    found
}

fn assignment(line: &str, names: &Names, format: &NumberFormat) -> Spans {
    let Some(sign) = line.find('=') else { return vec![] };
    let mut found: Spans =
        all(WORD, line, Role::Variable).filter(|(_, range)| range.start < sign).collect();
    let value = arithmetic(line, names, format);
    found.extend(value.into_iter().filter(|(_, range)| range.start > sign));
    found
}

fn boolean(line: &str, names: &Names, format: &NumberFormat) -> Spans {
    let mut found = numbers(line, format);
    let booleans = names.find(line).into_iter().filter(|m| matches!(m.entry.value, Value::Bool(_)));
    found.extend(booleans.map(|m| (Role::Variable, m.range)));
    let words =
        all(r"(?<![A-Za-z0-9_])(?:true|false|and|or|not|if|then|else)(?![A-Za-z0-9_])", line, Role::Specifier);
    found.extend(words.filter(|(_, range)| !names.contains(&line[range.clone()].to_lowercase())));
    found
}

fn percentage(line: &str, names: &Names, format: &NumberFormat) -> Spans {
    let mut found = numbers(line, format);
    let mut markers: Vec<&str> = currency::MARKERS.iter().map(|(marker, _)| *marker).collect();
    markers.sort_by_key(|marker| std::cmp::Reverse(marker.chars().count()));
    let markers: Vec<String> = markers.iter().map(|m| m.replace('$', r"\$")).collect();
    let money = format!(r"(?:{})\s*(?:{})", markers.join("|"), number(format));
    found.extend(all(&money, line, Role::Number));
    found.extend(names.find(line).into_iter().map(|m| (Role::Variable, m.range)));
    let words = all(WORD, line, Role::Variable);
    found.extend(words.filter(|(_, range)| names.contains(&line[range.clone()])));
    let keywords = all(
        r"(?i)(?<![A-Za-z0-9_])(?:of|on|off|is|what|as|a|to|percent|percentage|fraction|x|multiple|multiplier|if)(?![A-Za-z0-9_])",
        line,
        Role::Specifier,
    );
    found.extend(keywords.filter(|(_, range)| !names.contains(&line[range.clone()].to_lowercase())));
    found
}

/// Calculations with units, colored from the tokens the calculation used.
fn quantities(line: &str, names: &Names, context: &Context) -> Spans {
    let Some(tokens) = mixed::tokenize(line, context.format, context.units) else { return vec![] };
    let mut found = Vec::new();
    for (token, range) in tokens {
        match token {
            Token::Quantity(quantity) => {
                let unit = unit_range(&quantity.unit.label, line, range.clone());
                let number = range.start..unit.start;
                let number = number.start..line[number].strip_suffix(' ').map_or(unit.start, |_| unit.start - 1);
                found.push((Role::Number, number));
                found.push((Role::Unit, unit));
            }
            Token::Number(_) => found.push((Role::Number, range)),
            Token::Unit(unit) => {
                let count = utf16_len(&unit.label);
                let length = utf16_len(&line[range.clone()]);
                let skip = utf16_to_byte(&line[range.clone()], length.saturating_sub(count)).unwrap_or(0);
                found.push((Role::Unit, range.start + skip..range.end));
            }
            Token::Op(_) | Token::Of | Token::Open | Token::Close | Token::Percent => {
                found.push((Role::Operator, range));
            }
            Token::Word(word) => match word.to_lowercase().as_str() {
                "to" | "in" | "as" => found.push((Role::Specifier, range)),
                "per" => found.push((Role::Unit, range)),
                _ if names.contains(&word) => found.push((Role::Variable, range)),
                _ => {}
            },
        }
    }
    found
}

/// Where the unit starts inside `5 km`: at its label, or else after the digits.
fn unit_range(label: &str, line: &str, token: Range<usize>) -> Range<usize> {
    let text = line[token.clone()].trim_end_matches(' ');
    let end = token.start + text.len();
    let tail = text.len().checked_sub(label.len()).and_then(|at| text.get(at..));
    if tail.is_some_and(|tail| !label.is_empty() && tail.to_lowercase() == label.to_lowercase()) {
        return end - label.len()..end;
    }
    let digits = text.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').unwrap_or(text.len());
    let space = usize::from(text[digits..].starts_with(' '));
    match token.start + digits + space {
        start if start < end => start..end,
        _ => token.end..token.end,
    }
}

/// The r85 palette for geography/DMS rows: query keywords as specifiers,
/// numbers (with their trailing degree glyphs), quoted place names as units,
/// and radix/bitwise tokens like the base rows.
fn geo_spans(line: &str, format: &NumberFormat) -> Spans {
    let mut found: Spans = Vec::new();
    let digits = r"\b0[xbo][0-9a-zA-Z]*[0-9a-zA-Z]?";
    found.extend(all(digits, line, Role::Number));
    for (role, range) in all(r"<<<|>>>|&|\|", line, Role::Operator) {
        found.push((role, range));
    }
    for (role, range) in numbers(line, format) {
        let mut end = range.end;
        while let Some(c) = line[end..].chars().next() {
            if matches!(c, '\u{00B0}' | '\u{2032}' | '\u{2033}') {
                end += c.len_utf8();
            } else {
                break;
            }
        }
        let extended = range.start..end;
        if !found.iter().any(|(_, existing)| {
            existing.start < extended.end && extended.start < existing.end
        }) {
            found.push((role, extended));
        }
    }
    let keywords =
        r"(?i)(?:location of|latitude of|longitude of|distance between|as dms|as decimal)";
    for (role, range) in all(keywords, line, Role::Specifier) {
        let quotes_before = line[..range.start].chars().filter(|c| *c == '"').count();
        if quotes_before % 2 == 0 {
            found.push((role, range));
        }
    }
    let bytes = line.as_bytes();
    let mut from = 0;
    while from < bytes.len() {
        let Some(open) = line[from..].find('"').map(|i| from + i) else {
            break;
        };
        let Some(close) = line[open + 1..].find('"').map(|i| open + 1 + i) else {
            break;
        };
        found.push((Role::Unit, open + 1..close));
        from = close + 1;
    }
    found
}

fn label(line: &str) -> Spans {
    let text = trim(line);
    let start = line.find(text).unwrap_or(0);
    if text.ends_with(':') { vec![(Role::Label, start..start + text.len())] } else { vec![] }
}

fn specifiers(line: &str) -> impl Iterator<Item = (Role, Range<usize>)> {
    all(r"(?i)\b(?:to|in|per|as)\b", line, Role::Specifier)
}

fn numbers(line: &str, format: &NumberFormat) -> Spans {
    all(&number(format), line, Role::Number).collect()
}

fn variables(line: &str, names: &Names) -> Spans {
    let scalars = names.scalars();
    let is_call = |range: &Range<usize>| {
        functions::is_known(&line[range.clone()])
            && line[range.end..].trim_start_matches(' ').starts_with('(')
    };
    all(WORD, line, Role::Variable)
        .filter(|(_, range)| scalars.contains_key(&line[range.clone()]) && !is_call(range))
        .collect()
}

const WORD: &str = r"[\p{L}_]\w*";

fn grouping(format: &NumberFormat) -> String {
    let mut separators = vec![format.grouping_separator];
    separators.extend(&format.input_grouping);
    separators.iter().map(|c| format!(r"\x{{{:x}}}", u32::from(*c))).collect()
}

fn number(format: &NumberFormat) -> String {
    if format.legacy {
        return r"(?:\d{1,3}(?:,\d{3})+(?:\.\d+)?|\d+\.?\d*|\.\d+)".into();
    }
    let group = grouping(format);
    if format.decimal_comma() {
        format!(r"(?:(?:(?:\d{{1,3}}(?:[{group}]\d{{3}})+|\d+)(?:[,.]\d+)?|\d+[,.]|[,.]\d+|\.\d+))")
    } else {
        format!(r"(?:(?:(?:\d{{1,3}}(?:[{group}]\d{{3}})+|\d+)\.?\d*|\.\d+))")
    }
}

/// A number in running text: not part of a word, with a compact suffix.
fn natural_number(format: &NumberFormat) -> String {
    let (group, decimal) = match format {
        f if f.legacy => (",".to_owned(), r"\."),
        f => (grouping(f), if f.decimal_comma() { "[,.]" } else { r"\." }),
    };
    format!(
        r"(?<![A-Za-z0-9_])(?:\d{{1,3}}(?:[{group}]\d{{3}})+|\d+|\.\d+)(?:{decimal}\d+)?(?:[eE][+-]?\d+)?[kKmM]?(?![A-Za-z0-9_])"
    )
}

fn all(pattern: &str, line: &str, role: Role) -> std::vec::IntoIter<(Role, Range<usize>)> {
    let found: Spans = regex(pattern).find_iter(line).flatten().map(|m| (role, m.range())).collect();
    found.into_iter()
}

/// Patterns repeat on every keystroke, so each is compiled once.
fn regex(pattern: &str) -> Rc<Regex> {
    thread_local! {
        static COMPILED: RefCell<HashMap<String, Rc<Regex>>> = RefCell::default();
    }
    COMPILED.with_borrow_mut(|compiled| {
        if let Some(regex) = compiled.get(pattern) {
            return regex.clone();
        }
        let regex = Rc::new(Regex::new(pattern).expect("built-in pattern"));
        compiled.insert(pattern.to_owned(), regex.clone());
        regex
    })
}

/// Earlier and longer spans win; the rest keep what is left of them.
fn without_overlaps(mut found: Vec<Span>, length: usize) -> Vec<Span> {
    found.retain(|s| s.range.start < s.range.end && s.range.end <= length);
    found.sort_by_key(|s| (s.range.start, std::cmp::Reverse(s.range.len())));
    let mut covered = 0;
    let mut kept = Vec::new();
    for Span { role, range } in found {
        let start = range.start.max(covered);
        if start < range.end {
            covered = range.end;
            kept.push(Span { role, range: start..range.end });
        }
    }
    kept
}
