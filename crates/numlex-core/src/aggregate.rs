//! Totals, subtotals, grand totals and tag aggregates of a sheet.
//!
//! Every aggregate is fed by the same top-down pass: a row contributes its
//! evaluated scalar, never its displayed text or a per-row rounding override.

use crate::answer::Answer;
use crate::format::round_result;
use crate::logic;
use crate::names::{assignable, is_identifier, Names, Value};
use crate::number::NumericKind;
use crate::region::NumberFormat;
use crate::sheet::{LineResult, SheetLineAnalysis, SheetLineMetadata};
use crate::statistics;
use crate::text::trim;
use crate::REFERENCE;

/// The standalone legacy inline-total commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineTotalCommand {
    Section,
    Last(usize),
}

/// The strict standalone aggregate commands understood by the sheet loops.
#[derive(Debug, Clone, PartialEq)]
pub enum SheetAggregateCommand {
    Subtotal(Option<f64>),
    NamedSubtotal { name: String, percent: Option<f64> },
    GrandTotal,
    NamedGrandTotal(String),
}

/// `total` sums the eligible rows of the current legacy section; `total last N`
/// sums the last N logical rows of that section. An active name `total` wins.
pub fn parse_inline_total(line: &str, names: &Names) -> Option<InlineTotalCommand> {
    let trimmed = trim(line);
    if trimmed.is_empty() {
        return None;
    }
    let tokens: Vec<&str> = trimmed
        .split([' ', '\t'])
        .filter(|t| !t.is_empty())
        .collect();
    let head = *tokens.first()?;
    if !head.eq_ignore_ascii_case("total") {
        return None;
    }
    if names.contains("total") {
        return None;
    }
    match tokens.as_slice() {
        [_] => Some(InlineTotalCommand::Section),
        [_, last, count] if last.eq_ignore_ascii_case("last") => {
            let count = positive_line_count(count)?;
            Some(InlineTotalCommand::Last(count))
        }
        _ => None,
    }
}

fn positive_line_count(text: &str) -> Option<usize> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let value: u64 = text.parse().ok()?;
    // Where `usize` has 32 bits, more lines than it can count are all of them.
    (value >= 1).then_some(usize::try_from(value).unwrap_or(usize::MAX))
}

/// `subtotal` / `subtotal ± P%` / `<name> = subtotal[ ± P%]` and the grand
/// total forms. Bare keywords yield to an active variable of the same name.
pub fn parse_aggregate_command(
    line: &str,
    names: &Names,
    format: &NumberFormat,
) -> Option<SheetAggregateCommand> {
    let trimmed = trim(line);
    if trimmed.is_empty() {
        return None;
    }
    if let Some((left, right)) = logic::assignment(line) {
        let lhs = trim(left);
        if is_identifier(lhs) || assignable(lhs).is_some() {
            if let Some(percent) = subtotal_rhs(right, format) {
                return Some(SheetAggregateCommand::NamedSubtotal {
                    name: lhs.to_owned(),
                    percent,
                });
            }
            if is_grand_total_body(right) {
                return Some(SheetAggregateCommand::NamedGrandTotal(lhs.to_owned()));
            }
            return None;
        }
    }
    if !names.contains("subtotal") {
        if let Some(percent) = subtotal_rhs(trimmed, format) {
            return Some(SheetAggregateCommand::Subtotal(percent));
        }
    }
    if !names.contains("grand total") && is_grand_total_body(trimmed) {
        return Some(SheetAggregateCommand::GrandTotal);
    }
    None
}

/// Outer `None`: not a subtotal; `Some(None)`: plain subtotal; `Some(Some(p))`:
/// a subtotal adjusted by ratio `p` (already signed by the operator).
fn subtotal_rhs(raw: &str, format: &NumberFormat) -> Option<Option<f64>> {
    let tokens: Vec<&str> = trim(raw)
        .split([' ', '\t'])
        .filter(|t| !t.is_empty())
        .collect();
    let head = *tokens.first()?;
    if !head.eq_ignore_ascii_case("subtotal") {
        return None;
    }
    if tokens.len() == 1 {
        return Some(None);
    }
    if tokens.len() != 3 || !matches!(tokens[1], "+" | "-") {
        return None;
    }
    let ratio = parse_percent(tokens[2], format)?;
    if !ratio.is_finite() {
        return None;
    }
    Some(Some(if tokens[1] == "-" { -ratio } else { ratio }))
}

fn is_grand_total_body(raw: &str) -> bool {
    let tokens: Vec<&str> = trim(raw)
        .split([' ', '\t'])
        .filter(|t| !t.is_empty())
        .collect();
    tokens.len() == 2
        && tokens[0].eq_ignore_ascii_case("grand")
        && tokens[1].eq_ignore_ascii_case("total")
}

/// A percent literal of the aggregate commands: signed value divided by 100,
/// limited to ±1000 %.
fn parse_percent(text: &str, format: &NumberFormat) -> Option<f64> {
    let body = trim(text).strip_suffix('%')?;
    let percent = parse_number(body, format)?;
    (percent.is_finite() && percent.abs() <= 1_000.0).then_some(percent / 100.0)
}

/// A strict decimal literal under the active regional separators.
fn parse_number(raw: &str, format: &NumberFormat) -> Option<f64> {
    let trimmed = trim(raw);
    if trimmed.is_empty() || trimmed.chars().count() > 40 {
        return None;
    }
    let mut text = trimmed.to_owned();
    if format.decimal_comma() {
        let grouping = format.grouping_separator;
        text = text.replace(grouping, "");
        text = text.replace(',', ".");
    } else {
        text = text.replace(',', "");
        if !format.legacy {
            let separators: Vec<char> = std::iter::once(format.grouping_separator)
                .chain(format.input_grouping.iter().copied())
                .collect();
            for glyph in separators {
                text = text.replace(glyph, "");
            }
        }
    }
    if !valid_decimal(&text) {
        return None;
    }
    text.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn valid_decimal(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let integer_start = i;
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    let had_integer = i > integer_start;
    if bytes.get(i) == Some(&b'.') {
        i += 1;
        let frac_start = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if !had_integer && i == frac_start {
            return false;
        }
    } else if !had_integer {
        return false;
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(bytes.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let digits = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == digits {
            return false;
        }
    }
    i == bytes.len()
}

/// What one row contributes to inline totals and aggregates.
#[derive(Debug, Clone, PartialEq)]
pub enum CommandOutcome {
    Result {
        result: LineResult,
        metadata: SheetLineMetadata,
        is_dynamic: bool,
    },
}

/// The single O(n) aggregate state shared by sheet evaluation and resolution.
#[derive(Debug, Default)]
pub struct SheetAggregateState {
    legacy_sum: f64,
    legacy_overflow: bool,
    legacy_dynamic: bool,
    legacy_history: Vec<LegacySlot>,
    subtotal_sum: f64,
    subtotal_overflow: bool,
    subtotal_dynamic: bool,
    grand_values: Vec<(f64, bool)>,
}

#[derive(Debug, Clone, PartialEq)]
struct LegacySlot {
    contribution: Option<f64>,
    is_dynamic: bool,
}

impl SheetAggregateState {
    pub fn new() -> Self {
        Self::default()
    }

    /// The source-aware eligibility of one evaluated row.
    pub fn contribution(result: &LineResult, projection: &str) -> Option<f64> {
        let body = trim(projection);
        if body == REFERENCE.to_string() {
            return None;
        }
        if logic::is_assignment(body) {
            return None;
        }
        match result {
            LineResult::Answer(Answer::Number {
                value,
                unit: None,
                kind,
                ..
            }) if value.is_finite() => match kind {
                NumericKind::Duration | NumericKind::Timespan | NumericKind::TimecodeSeconds => {
                    None
                }
                NumericKind::Plain
                | NumericKind::Fraction
                | NumericKind::Percent
                | NumericKind::Multiplier => Some(*value),
            },
            LineResult::Answer(Answer::Variable { value, .. }) if value.is_finite() => Some(*value),
            LineResult::Answer(Answer::Integer { value, .. }) => Some(*value as f64),
            LineResult::Answer(Answer::IntegerVariable { value, .. }) => Some(*value as f64),
            _ => None,
        }
    }

    /// Supplies one completed logical row to both sections and its legacy slot.
    pub fn observe(
        &mut self,
        result: &LineResult,
        projection: &str,
        is_derived: bool,
        is_dynamic: bool,
    ) {
        let contribution = if is_derived {
            None
        } else {
            Self::contribution(result, projection)
        };
        self.legacy_history.push(LegacySlot {
            contribution,
            is_dynamic,
        });
        let Some(c) = contribution else { return };
        if is_dynamic {
            self.legacy_dynamic = true;
            self.subtotal_dynamic = true;
        }
        add_to(c, &mut self.legacy_sum, &mut self.legacy_overflow);
        add_to(c, &mut self.subtotal_sum, &mut self.subtotal_overflow);
    }

    /// A heading, divider or legacy boundary resets both sections, not the
    /// grand list.
    pub fn boundary(&mut self) {
        self.reset_legacy_section();
        self.subtotal_sum = 0.0;
        self.subtotal_overflow = false;
        self.subtotal_dynamic = false;
    }

    pub fn resolve_legacy_total(&mut self, command: InlineTotalCommand) -> (LineResult, bool) {
        let outcome = self.legacy_total_outcome(command);
        self.reset_legacy_section();
        outcome
    }

    fn legacy_total_outcome(&self, command: InlineTotalCommand) -> (LineResult, bool) {
        match command {
            InlineTotalCommand::Section => {
                if self.legacy_overflow {
                    return (LineResult::error("Invalid expression"), self.legacy_dynamic);
                }
                (
                    LineResult::number(round_result(self.legacy_sum), None),
                    self.legacy_dynamic,
                )
            }
            InlineTotalCommand::Last(line_count) => {
                let mut sum = 0.0;
                let mut overflow = false;
                let mut dynamic = false;
                let start = self.legacy_history.len().saturating_sub(line_count);
                for slot in &self.legacy_history[start..] {
                    let Some(c) = slot.contribution else { continue };
                    if slot.is_dynamic {
                        dynamic = true;
                    }
                    if overflow {
                        continue;
                    }
                    let next = sum + c;
                    if next.is_finite() {
                        sum = next;
                    } else {
                        overflow = true;
                    }
                }
                if overflow {
                    return (LineResult::error("Invalid expression"), dynamic);
                }
                (LineResult::number(round_result(sum), None), dynamic)
            }
        }
    }

    fn reset_legacy_section(&mut self) {
        self.legacy_sum = 0.0;
        self.legacy_overflow = false;
        self.legacy_dynamic = false;
        self.legacy_history.clear();
    }

    /// Resolves `subtotal[ ± P%]` and resets the subtotal section. The raw
    /// unrounded value rides back for the grand list.
    pub fn resolve_subtotal(&mut self, percent: Option<f64>) -> (LineResult, Option<f64>, bool) {
        let dynamic = self.subtotal_dynamic;
        let outcome = if self.subtotal_overflow {
            (LineResult::error("Invalid expression"), None)
        } else {
            let base = self.subtotal_sum;
            let raw = percent.map_or(base, |p| base * (1.0 + p));
            if raw.is_finite() {
                (LineResult::number(round_result(raw), None), Some(raw))
            } else {
                (LineResult::error("Invalid expression"), None)
            }
        };
        self.subtotal_sum = 0.0;
        self.subtotal_overflow = false;
        self.subtotal_dynamic = false;
        (outcome.0, outcome.1, dynamic)
    }

    pub fn record_grand_value(&mut self, raw: f64, is_dynamic: bool) {
        if raw.is_finite() {
            self.grand_values.push((raw, is_dynamic));
        }
    }

    /// Sums the successful subtotal rows; fewer than two is the quiet error.
    pub fn resolve_grand_total(&self) -> (LineResult, bool) {
        let dynamic = self.grand_values.iter().any(|(_, d)| *d);
        if self.grand_values.len() < 2 {
            return (LineResult::error("Invalid expression"), dynamic);
        }
        let mut sum = 0.0;
        for (value, _) in &self.grand_values {
            let next = sum + value;
            if !next.is_finite() {
                return (LineResult::error("Invalid expression"), dynamic);
            }
            sum = next;
        }
        (LineResult::number(round_result(sum), None), dynamic)
    }

    pub fn successful_subtotal_count(&self) -> usize {
        self.grand_values.len()
    }
}

fn add_to(c: f64, sum: &mut f64, overflow: &mut bool) {
    if *overflow {
        return;
    }
    let next = *sum + c;
    if next.is_finite() {
        *sum = next;
    } else {
        *overflow = true;
    }
}

/// Resolves one aggregate command against the shared state and performs the
/// optional named assignment. A named subtotal at a constant is an error row
/// and never enters the grand list.
pub fn resolve_aggregate_command(
    command: &SheetAggregateCommand,
    names: &mut Names,
    aggregate: &mut SheetAggregateState,
) -> (LineResult, SheetLineMetadata, bool) {
    match command {
        SheetAggregateCommand::Subtotal(percent) => {
            let (result, raw, dynamic) = aggregate.resolve_subtotal(*percent);
            if let Some(raw) = raw {
                if matches!(result, LineResult::Answer(Answer::Number { .. })) {
                    aggregate.record_grand_value(raw, dynamic);
                }
            }
            (result, SheetLineMetadata::Subtotal, dynamic)
        }
        SheetAggregateCommand::NamedSubtotal { name, percent } => {
            let (result, raw, dynamic) = aggregate.resolve_subtotal(*percent);
            if names.is_constant(name) {
                return (
                    LineResult::error("Cannot assign to constant"),
                    SheetLineMetadata::Subtotal,
                    dynamic,
                );
            }
            if let Some(raw) = raw {
                names.set(
                    name,
                    Value::Scalar {
                        value: raw,
                        kind: NumericKind::Plain,
                        fraction: None,
                    },
                );
                aggregate.record_grand_value(raw, dynamic);
            }
            (result, SheetLineMetadata::Subtotal, dynamic)
        }
        SheetAggregateCommand::GrandTotal => {
            let (result, dynamic) = aggregate.resolve_grand_total();
            (result, SheetLineMetadata::GrandTotal, dynamic)
        }
        SheetAggregateCommand::NamedGrandTotal(name) => {
            let (result, dynamic) = aggregate.resolve_grand_total();
            let final_result = if names.is_constant(name) {
                LineResult::error("Cannot assign to constant")
            } else {
                if let LineResult::Answer(Answer::Number { value, .. }) = &result {
                    names.set(
                        name,
                        Value::Scalar {
                            value: *value,
                            kind: NumericKind::Plain,
                            fraction: None,
                        },
                    );
                }
                result
            };
            (final_result, SheetLineMetadata::GrandTotal, dynamic)
        }
    }
}

/// Kinds of the strict tag-aggregate queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagAggregateKind {
    Total,
    Average,
    Count,
    Median,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TagAggregateCommand {
    pub kind: TagAggregateKind,
    pub tag_key: String,
    pub tag_spelling: String,
}

/// Parses `total|average|count|median of #tag` from the shared line analysis.
pub fn parse_tag_aggregate(analysis: &SheetLineAnalysis) -> Option<TagAggregateCommand> {
    if analysis.kind != crate::sheet::SheetLineKind::Expression || analysis.tags.len() != 1 {
        return None;
    }
    let tokens: Vec<String> = trim(&analysis.evaluation_projection)
        .split([' ', '\t'])
        .filter(|t| !t.is_empty())
        .map(str::to_lowercase)
        .collect();
    if tokens.len() != 2 || tokens[1] != "of" {
        return None;
    }
    let kind = match tokens[0].as_str() {
        "total" => TagAggregateKind::Total,
        "average" => TagAggregateKind::Average,
        "count" => TagAggregateKind::Count,
        "median" => TagAggregateKind::Median,
        _ => return None,
    };
    let tag = &analysis.tags[0];
    Some(TagAggregateCommand {
        kind,
        tag_key: tag.key.clone(),
        tag_spelling: tag.spelling.clone(),
    })
}

#[derive(Debug, Clone, Default)]
struct TagBucket {
    count: usize,
    sum: f64,
    overflowed: bool,
    values: Vec<f64>,
    has_dynamic: bool,
}

/// Per-tag aggregates for the current divider-delimited segment.
#[derive(Debug, Default)]
pub struct TagAggregateState {
    buckets: std::collections::HashMap<String, TagBucket>,
}

impl TagAggregateState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn boundary(&mut self) {
        self.buckets.clear();
    }

    pub fn observe(
        &mut self,
        tags: &[crate::sheet::LineTag],
        value: Option<f64>,
        is_dynamic: bool,
    ) {
        let Some(value) = value.filter(|v| v.is_finite()) else {
            return;
        };
        for tag in tags {
            let bucket = self.buckets.entry(tag.key.clone()).or_default();
            bucket.count += 1;
            if is_dynamic {
                bucket.has_dynamic = true;
            }
            if !bucket.overflowed {
                let next = bucket.sum + value;
                if next.is_finite() {
                    bucket.sum = next;
                } else {
                    bucket.overflowed = true;
                }
            }
            bucket.values.push(value);
        }
    }

    pub fn resolve(&self, command: &TagAggregateCommand) -> (LineResult, bool) {
        let empty = TagBucket::default();
        let bucket = self.buckets.get(&command.tag_key).unwrap_or(&empty);
        match command.kind {
            TagAggregateKind::Count => (
                LineResult::number(bucket.count as f64, None),
                bucket.has_dynamic,
            ),
            TagAggregateKind::Total => {
                if bucket.overflowed {
                    (LineResult::error("Invalid expression"), bucket.has_dynamic)
                } else {
                    (
                        LineResult::number(round_result(bucket.sum), None),
                        bucket.has_dynamic,
                    )
                }
            }
            TagAggregateKind::Average => match statistics::average(&bucket.values) {
                Some(mean) => (
                    LineResult::number(round_result(mean), None),
                    bucket.has_dynamic,
                ),
                None => (LineResult::error("Invalid expression"), bucket.has_dynamic),
            },
            TagAggregateKind::Median => match statistics::median(&bucket.values) {
                Some(median) => (
                    LineResult::number(round_result(median), None),
                    bucket.has_dynamic,
                ),
                None => (LineResult::error("Invalid expression"), bucket.has_dynamic),
            },
        }
    }

    pub fn count_for(&self, tag_key: &str) -> usize {
        self.buckets.get(tag_key).map_or(0, |b| b.count)
    }
}
