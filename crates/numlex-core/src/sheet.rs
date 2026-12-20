//! Sheets: logical lines, comments, headings, tags, totals and linked answers.
//!
//! One logical line is one `\n`-separated element, including blank lines and
//! the trailing line after a final newline. Lines evaluate strictly top-down
//! in one shared environment; a reference token may only point at a line above.

use crate::aggregate::{
    parse_aggregate_command, parse_inline_total, parse_tag_aggregate, resolve_aggregate_command,
    SheetAggregateCommand, SheetAggregateState, TagAggregateState,
};
use crate::answer::Answer;
use crate::budget;
use crate::line::{self, Context};
use crate::logic;
use crate::names::Names;
use crate::random::RandomContext;
use crate::text;
use std::collections::HashSet;
use std::rc::Rc;
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

/// What one logical line evaluated to.
#[derive(Debug, Clone, PartialEq)]
pub enum LineResult {
    Blank,
    Skip,
    Title(String),
    Answer(Answer),
    /// A line that is only an inactive reference token.
    BrokenToken {
        line: usize,
    },
}

impl LineResult {
    pub fn number(value: f64, unit: Option<String>) -> Self {
        LineResult::Answer(Answer::Number {
            value,
            unit,
            kind: crate::number::NumericKind::Plain,
            fraction: None,
        })
    }

    pub fn error(message: &'static str) -> Self {
        LineResult::Answer(Answer::error(message))
    }
}

/// The derived role of a source row. Never stored: re-derived each pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetLineMetadata {
    Ordinary,
    LegacyTotal,
    Subtotal,
    GrandTotal,
    TagAggregate,
    Divider,
    Dynamic,
}

impl SheetLineMetadata {
    /// Derived aggregate rows and dividers never contribute to a section.
    pub fn is_derived(self) -> bool {
        !matches!(
            self,
            SheetLineMetadata::Ordinary | SheetLineMetadata::Dynamic
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SheetLine {
    pub source_line_index: usize,
    pub result: LineResult,
    /// A successful legacy `total` row, rendered with its rule.
    pub is_total: bool,
    pub metadata: SheetLineMetadata,
    /// The executed result depended on a random draw.
    pub is_dynamic: bool,
}

impl SheetLine {
    pub fn is_derived(&self) -> bool {
        self.metadata.is_derived()
    }
}

/// A tag at the end of a source line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineTag {
    /// The identifier as written, without `#`.
    pub spelling: String,
    /// NFC + lowercased lookup key.
    pub key: String,
    /// UTF-16 range of the full `#tag` in the original line.
    pub span: std::ops::Range<usize>,
    /// UTF-16 range of the identifier without `#`.
    pub name_span: std::ops::Range<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetLineKind {
    Blank,
    /// Exactly `# ` at the start of the line.
    Heading,
    /// `// ` (a titled comment).
    CommentTitle,
    /// `//` (a quiet comment).
    Comment,
    /// A standalone exact `---` (outer spaces tolerated).
    Divider,
    /// The body is empty but the line carried tags.
    TagOnly,
    /// Kept for compatibility; current parsing treats it as an expression.
    TotalCommand,
    Expression,
}

/// The immutable structural parse of one logical line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetLineAnalysis {
    pub source: String,
    pub kind: SheetLineKind,
    /// What the evaluator consumes: heading body, or body without tags.
    pub evaluation_projection: String,
    /// The source without the terminal tag suffix.
    pub body: String,
    pub tags: Vec<LineTag>,
    /// UTF-16 offset added to a projection position to get the source line.
    pub projection_offset: usize,
}

impl SheetLineAnalysis {
    pub const TAG_MAX_GRAPHEMES: usize = 64;

    pub fn parse(source: &str) -> Self {
        let trimmed = text::trim(source);
        let simple = |kind, projection: String, body: String, offset| SheetLineAnalysis {
            source: source.to_owned(),
            kind,
            evaluation_projection: projection,
            body,
            tags: Vec::new(),
            projection_offset: offset,
        };
        if trimmed.is_empty() {
            return simple(SheetLineKind::Blank, String::new(), source.to_owned(), 0);
        }
        if trimmed == "---" {
            return simple(SheetLineKind::Divider, String::new(), source.to_owned(), 0);
        }
        if let Some(body) = source.strip_prefix("# ") {
            return simple(
                SheetLineKind::Heading,
                body.to_owned(),
                source.to_owned(),
                2,
            );
        }
        if source.starts_with("//") {
            let kind = if source.starts_with("// ") {
                SheetLineKind::CommentTitle
            } else {
                SheetLineKind::Comment
            };
            return simple(kind, String::new(), source.to_owned(), 0);
        }

        // Terminal tag suffix: parse backwards over whitespace-separated tokens.
        let mut tags: Vec<LineTag> = Vec::new();
        let mut suffix_start: Option<usize> = None;
        let chars: Vec<(usize, char)> = source.char_indices().collect();
        let mut cursor = chars.len();
        while cursor > 0 {
            let mut token_end = cursor;
            while token_end > 0 && chars[token_end - 1].1.is_whitespace() {
                token_end -= 1;
            }
            if token_end == 0 {
                break;
            }
            let mut token_start = token_end;
            while token_start > 0 && !chars[token_start - 1].1.is_whitespace() {
                token_start -= 1;
            }
            let byte_start = chars[token_start].0;
            let byte_end = if token_end < chars.len() {
                chars[token_end].0
            } else {
                source.len()
            };
            let token = &source[byte_start..byte_end];
            let Some(name) = token.strip_prefix('#').filter(|n| valid_tag_identifier(n)) else {
                break;
            };
            let span_start = utf16_len(&source[..byte_start]);
            let span_end = span_start + utf16_len(token);
            let tag = LineTag {
                spelling: name.to_owned(),
                key: tag_key(name),
                span: span_start..span_end,
                name_span: span_start + 1..span_end,
            };
            if let Some(existing) = tags.iter().position(|t| t.key == tag.key) {
                tags[existing] = tag;
            } else {
                tags.insert(0, tag);
            }
            suffix_start = Some(byte_start);
            cursor = token_start;
        }
        let Some(start) = suffix_start.filter(|_| !tags.is_empty()) else {
            return simple(
                SheetLineKind::Expression,
                source.to_owned(),
                source.to_owned(),
                0,
            );
        };
        let prefix = &source[..start];
        let body = text::trim(prefix).to_owned();
        let leading = prefix
            .chars()
            .take_while(|c| matches!(c, ' ' | '\t'))
            .map(char::len_utf16)
            .sum();
        let kind = if body.is_empty() {
            SheetLineKind::TagOnly
        } else {
            SheetLineKind::Expression
        };
        SheetLineAnalysis {
            source: source.to_owned(),
            kind,
            evaluation_projection: body.clone(),
            body,
            tags,
            projection_offset: if kind == SheetLineKind::TagOnly {
                0
            } else {
                leading
            },
        }
    }
}

fn valid_tag_identifier(raw: &str) -> bool {
    if raw.is_empty() {
        return false;
    }
    let canonical: String = raw.nfc().collect();
    let graphemes: Vec<&str> = canonical.graphemes(true).collect();
    if graphemes.is_empty() || graphemes.len() > SheetLineAnalysis::TAG_MAX_GRAPHEMES {
        return false;
    }
    let first = graphemes[0];
    if !first.chars().all(|c| c.is_alphabetic()) {
        return false;
    }
    graphemes.iter().skip(1).all(|g| {
        g.chars()
            .all(|c| c.is_alphabetic() || is_decimal_digit(c) || c == '_' || c == '-')
    })
}

/// Unicode decimal digits (Nd), as `CharacterSet.decimalDigits` accepts them
/// for tag names. Numeric symbols such as `²` do not qualify.
fn is_decimal_digit(c: char) -> bool {
    const RANGES: &[(u32, u32)] = &[
        (0x0030, 0x0039),
        (0x0660, 0x0669),
        (0x06F0, 0x06F9),
        (0x07C0, 0x07C9),
        (0x0966, 0x096F),
        (0x09E6, 0x09EF),
        (0x0A66, 0x0A6F),
        (0x0AE6, 0x0AEF),
        (0x0B66, 0x0B6F),
        (0x0BE6, 0x0BEF),
        (0x0C66, 0x0C6F),
        (0x0CE6, 0x0CEF),
        (0x0D66, 0x0D6F),
        (0x0DE6, 0x0DEF),
        (0x0E50, 0x0E59),
        (0x0ED0, 0x0ED9),
        (0x0F20, 0x0F29),
        (0x1040, 0x1049),
        (0x1090, 0x1099),
        (0x17E0, 0x17E9),
        (0x1810, 0x1819),
        (0x1946, 0x194F),
        (0x19D0, 0x19D9),
        (0x1A80, 0x1A89),
        (0x1A90, 0x1A99),
        (0x1B50, 0x1B59),
        (0x1BB0, 0x1BB9),
        (0x1C40, 0x1C49),
        (0x1C50, 0x1C59),
        (0xA620, 0xA629),
        (0xA8D0, 0xA8D9),
        (0xA900, 0xA909),
        (0xA9D0, 0xA9D9),
        (0xA9F0, 0xA9F9),
        (0xAA50, 0xAA59),
        (0xABF0, 0xABF9),
        (0xFF10, 0xFF19),
        (0x104A0, 0x104A9),
        (0x10D30, 0x10D39),
        (0x11066, 0x1106F),
        (0x110F0, 0x110F9),
        (0x11136, 0x1113F),
        (0x111D0, 0x111D9),
        (0x112F0, 0x112F9),
        (0x11450, 0x11459),
        (0x114D0, 0x114D9),
        (0x11650, 0x11659),
        (0x116C0, 0x116C9),
        (0x11730, 0x11739),
        (0x118E0, 0x118E9),
        (0x11950, 0x11959),
        (0x11C50, 0x11C59),
        (0x11D50, 0x11D59),
        (0x11DA0, 0x11DA9),
        (0x16A60, 0x16A69),
        (0x16AC0, 0x16AC9),
        (0x16B50, 0x16B59),
        (0x1D7CE, 0x1D7FF),
        (0x1E140, 0x1E149),
        (0x1E2F0, 0x1E2FF),
        (0x1E950, 0x1E959),
        (0x1FBF0, 0x1FBF9),
    ];
    let code = c as u32;
    RANGES.iter().any(|&(lo, hi)| (lo..=hi).contains(&code))
}

fn tag_key(name: &str) -> String {
    name.nfc().collect::<String>().to_lowercase()
}

pub fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// Byte offset for a UTF-16 offset; `None` when it splits a surrogate pair.
pub fn utf16_to_byte(text: &str, units: usize) -> Option<usize> {
    let mut seen = 0;
    for (byte, c) in text.char_indices() {
        if seen == units {
            return Some(byte);
        }
        seen += c.len_utf16();
        if seen > units {
            return None;
        }
    }
    (seen == units).then_some(text.len())
}

/// UTF-16 length of the byte prefix.
pub fn byte_to_utf16(text: &str, byte: usize) -> usize {
    utf16_len(&text[..byte])
}

/// Evaluates every logical line of a sheet, top-down, in one shared
/// environment. `names` accumulates declarations and is updated in place.
pub fn evaluate(content: &str, names: &mut Names, context: &Context) -> Vec<SheetLine> {
    let ephemeral = RandomContext::new(None, Rc::default());
    let random = context.random.unwrap_or(&ephemeral);
    let ctx = Context {
        random: Some(random),
        ..*context
    };

    let mut aggregate = SheetAggregateState::new();
    let mut tag_aggregates = TagAggregateState::new();
    let mut dynamic_names: HashSet<String> = HashSet::new();
    let mut rows = Vec::new();

    for (index, line) in content.split('\n').enumerate() {
        let analysis = SheetLineAnalysis::parse(line);
        let result: LineResult;
        let mut is_total = false;
        let mut metadata = SheetLineMetadata::Ordinary;
        let mut is_dynamic = false;
        let mut occupies_legacy_slot = true;
        let mut is_derived = false;

        match analysis.kind {
            SheetLineKind::Blank | SheetLineKind::Comment | SheetLineKind::TagOnly => {
                result = LineResult::Blank;
            }
            SheetLineKind::Heading => {
                result = LineResult::Blank;
                aggregate.boundary();
                occupies_legacy_slot = false;
            }
            SheetLineKind::CommentTitle => {
                result = LineResult::Title(text::trim(&line[2..]).to_owned());
            }
            SheetLineKind::Divider => {
                result = LineResult::Blank;
                metadata = SheetLineMetadata::Divider;
                aggregate.boundary();
                tag_aggregates.boundary();
                occupies_legacy_slot = false;
            }
            SheetLineKind::TotalCommand | SheetLineKind::Expression => {
                let work = analysis.evaluation_projection.as_str();
                random.begin_line(&format!("{}", index + 1));
                if let Some(command) = parse_tag_aggregate(&analysis) {
                    let (answer, dynamic) = tag_aggregates.resolve(&command);
                    result = answer;
                    metadata = SheetLineMetadata::TagAggregate;
                    is_total = true;
                    is_dynamic = dynamic;
                    is_derived = true;
                } else if let Some(command) = parse_inline_total(work, names) {
                    let (answer, dynamic) = aggregate.resolve_legacy_total(command);
                    if matches!(answer, LineResult::Answer(Answer::Number { .. })) {
                        is_total = true;
                        metadata = SheetLineMetadata::LegacyTotal;
                    }
                    is_dynamic = dynamic;
                    result = answer;
                    occupies_legacy_slot = false;
                } else if let Some(command) = parse_aggregate_command(work, names, context.format) {
                    let (answer, meta, dynamic) =
                        resolve_aggregate_command(&command, names, &mut aggregate);
                    if dynamic {
                        match &command {
                            SheetAggregateCommand::NamedSubtotal { name, .. }
                            | SheetAggregateCommand::NamedGrandTotal(name) => {
                                dynamic_names.insert(name.clone());
                            }
                            _ => {}
                        }
                    }
                    result = answer;
                    metadata = meta;
                    is_total = true;
                    is_dynamic = dynamic;
                    is_derived = true;
                } else if budget::accepts(work) {
                    if let Some(answer) = line::evaluate(work, names, &ctx) {
                        result = LineResult::Answer(answer);
                        let consumed = random.did_consume();
                        let referenced = names
                            .find(work)
                            .iter()
                            .any(|m| dynamic_names.contains(&m.entry.name));
                        if consumed || referenced {
                            is_dynamic = true;
                            metadata = SheetLineMetadata::Dynamic;
                            if let Some(lhs) = logic::assigned_name(work) {
                                dynamic_names.insert(lhs);
                            }
                        }
                        let eligible = SheetAggregateState::contribution(&result, work);
                        tag_aggregates.observe(&analysis.tags, eligible, is_dynamic);
                    } else {
                        result = LineResult::Skip;
                    }
                } else {
                    result = LineResult::Skip;
                }
            }
        }

        if occupies_legacy_slot {
            aggregate.observe(
                &result,
                &analysis.evaluation_projection,
                is_derived,
                is_dynamic,
            );
        }
        rows.push(SheetLine {
            source_line_index: index,
            result,
            is_total,
            metadata,
            is_dynamic,
        });
    }
    rows
}
