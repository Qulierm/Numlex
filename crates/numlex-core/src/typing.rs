//! What happens to a line while it is typed: `5*1000` becomes `5 × 1,000`.
//! Only its looks change: a rewrite that would change the meaning is dropped.

use crate::aggregate::{
    parse_aggregate_command, parse_inline_total, parse_tag_aggregate, InlineTotalCommand, SheetAggregateCommand,
    TagAggregateKind,
};
use crate::answer::Answer;
use crate::budget;
use crate::currency;
use crate::functions;
use crate::line::{self, Context};
use crate::logic::assignment;
use crate::names::{assignable, is_name_letter, is_simple, Names};
use crate::region::NumberFormat;
use crate::sheet::{SheetLineAnalysis, SheetLineKind};
use crate::units::catalog::resolve_token;
use crate::REFERENCE;
use fancy_regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Typing {
    /// `1+1` becomes `1 + 1`.
    pub pad_operators: bool,
    /// `*` becomes `×`.
    pub replace_asterisk: bool,
    /// A backtick becomes `+`.
    pub replace_backtick: bool,
    /// Letters between digits: `5p5`, `5m5`, `5x5` and `5d5`.
    pub quick_operators: bool,
    /// `10000` becomes `10,000`.
    pub group_numbers: bool,
}

/// The line as it should look, if that differs. `names` are the ones above it.
pub fn format_line(line: &str, typing: &Typing, names: &Names, context: &Context) -> Option<String> {
    if !matches!(SheetLineAnalysis::parse(line).kind, SheetLineKind::Expression | SheetLineKind::TotalCommand)
        || !budget::accepts(line)
    {
        return None;
    }
    let format = context.format;
    if let Some(timestamp) = restored_timestamp(line, format) {
        return (timestamp != line).then_some(timestamp);
    }
    let shape = Shape::of(line, names, context)?;
    let typed = glyphs(line, typing);
    let meaning = Meaning::of(&typed, names, context);
    let pass = |text: &str, is_grouping: bool| {
        if is_grouping {
            (typing.group_numbers && shape.can_group).then(|| group_digits(text, format)).flatten()
        } else {
            typing.pad_operators.then(|| shape.space(text, typing, names))
        }
    };
    let again = |text: &str| {
        let spaced = pass(text, false).unwrap_or_else(|| text.to_owned());
        pass(&spaced, true).unwrap_or(spaced)
    };
    let without_groups = |text: &str| {
        let chars: Vec<char> = text.chars().collect();
        let is_digit = |i: usize| chars.get(i).is_some_and(char::is_ascii_digit);
        let is_group = |i: usize| is_separator(chars[i], format) && i > 0 && is_digit(i - 1) && is_digit(i + 1);
        (0..chars.len()).filter(|i| !is_group(*i)).map(|i| chars[i]).collect::<String>()
    };
    let keeps_meaning = |text: &str, is_grouping: bool| {
        let changed = Meaning::of(text, names, context);
        let is_same = if meaning.is_proven() {
            changed == meaning
        } else {
            // A line that is still being typed may be spaced, not regrouped.
            !is_grouping && changed.tags == meaning.tags
        };
        // A text the pass would change again would never come to rest.
        let next = again(text);
        is_same && (next == text || (!is_grouping && without_groups(&next) == without_groups(text)))
    };
    let mut text = typed.clone();
    for is_grouping in [false, true] {
        if let Some(changed) = pass(&text, is_grouping).filter(|t| *t != text) {
            if keeps_meaning(&changed, is_grouping) {
                text = changed;
            }
        }
    }
    (text != line).then_some(text)
}

/// What the sheet does with a line.
#[derive(PartialEq)]
struct Meaning {
    kind: SheetLineKind,
    tags: Vec<String>,
    total: Option<InlineTotalCommand>,
    aggregate: Option<SheetAggregateCommand>,
    tag_aggregate: Option<TagAggregateKind>,
    answer: Option<Answer>,
}

impl Meaning {
    fn of(text: &str, names: &Names, context: &Context) -> Meaning {
        let analysis = SheetLineAnalysis::parse(text);
        let body = &analysis.evaluation_projection;
        Meaning {
            kind: analysis.kind,
            tags: analysis.tags.iter().map(|tag| tag.key.clone()).collect(),
            total: parse_inline_total(body, names),
            aggregate: parse_aggregate_command(body, names, context.format),
            tag_aggregate: parse_tag_aggregate(&analysis).map(|command| command.kind),
            answer: evaluate(body, names, context),
        }
    }

    fn is_proven(&self) -> bool {
        self.total.is_some()
            || self.aggregate.is_some()
            || self.tag_aggregate.is_some()
            || self.answer.as_ref().is_some_and(|answer| !matches!(answer, Answer::Error(_)))
    }
}

fn evaluate(text: &str, names: &Names, context: &Context) -> Option<Answer> {
    evaluate_into(text, &mut names.clone(), context)
}

/// Any number stands for a link, and nothing is drawn at random: only the
/// shape of the line matters here.
fn evaluate_into(text: &str, names: &mut Names, context: &Context) -> Option<Answer> {
    line::evaluate(&text.replace(REFERENCE, "1"), names, &Context { random: None, ..*context })
}

/// Formats the given lines of a sheet, counted from 0. The edits are in order
/// and do not overlap.
pub fn format_lines(content: &str, lines: &[usize], typing: &Typing, names: &mut Names, context: &Context) -> Vec<Edit> {
    let Some(last) = lines.iter().max() else { return Vec::new() };
    let mut all = Vec::new();
    let mut start = 0;
    for (i, line) in content.split('\n').enumerate().take(last + 1) {
        if lines.contains(&i) {
            if let Some(text) = format_line(line, typing, names, context) {
                let shifted = |edit: Edit| Edit { from: edit.from + start, to: edit.to + start, ..edit };
                all.extend(edits(line, &text).into_iter().map(shifted));
            }
        }
        let analysis = SheetLineAnalysis::parse(line);
        if i < *last && analysis.kind == SheetLineKind::Expression {
            evaluate_into(&analysis.evaluation_projection, names, context);
        }
        start += line.encode_utf16().count() + 1;
    }
    all
}

struct Shape {
    /// Prose around amounts, where most signs are part of words.
    is_natural: bool,
    can_group: bool,
}

impl Shape {
    /// `None` for lines that are no calculation.
    fn of(line: &str, names: &Names, context: &Context) -> Option<Shape> {
        if is_natural(line, names) {
            return Some(Shape { is_natural: true, can_group: true });
        }
        let (is_natural, can_group) = match evaluate(line, names, context)? {
            Answer::Number { value, .. } => (false, value.is_finite()),
            Answer::Money { value, .. } => (true, value.is_finite()),
            Answer::Variable { .. } => (false, true),
            Answer::Integer { .. } | Answer::IntegerVariable { .. } | Answer::Error(_) => (false, false),
            _ => return None,
        };
        Some(Shape { is_natural, can_group })
    }

    fn space(&self, text: &str, typing: &Typing, names: &Names) -> String {
        if self.is_natural {
            space_natural(text, typing.replace_asterisk, names)
        } else {
            space_math(text, typing.replace_asterisk, names)
        }
    }
}

fn is_natural(line: &str, names: &Names) -> bool {
    const TIME: &str = "(?:s|sec|secs|second|seconds|min|mins|minute|minutes|h|hr|hrs|hour|hours|d|day|days|w|wk|wks|week|weeks)";
    static PER_TIME: LazyLock<Vec<Regex>> = LazyLock::new(|| {
        [r"(?<![A-Za-z0-9_])per\s+", r"/\s*", r"(?<![A-Za-z0-9_])[0-9]+(?:\.[0-9]+)?\s+"]
            .iter()
            .filter_map(|start| Regex::new(&format!("(?i){start}{TIME}(?![a-z0-9])")).ok())
            .collect()
    });
    !currency::mentions(line).is_empty()
        || assignment(line).and_then(|(left, _)| assignable(left)).is_some_and(|name| name.contains(' '))
        || PER_TIME.iter().any(|regex| regex.is_match(line).unwrap_or(false))
        || names.find(line).iter().any(|found| !is_simple(&found.entry.name))
}

// Signs

fn glyphs(line: &str, typing: &Typing) -> String {
    let chars: Vec<char> = line.chars().collect();
    let at = |i: usize| chars.get(i).copied().unwrap_or(' ');
    let mut out = chars.clone();
    for (i, c) in chars.iter().enumerate() {
        let quick = || {
            let sign = match c {
                'p' => '+',
                'm' => '-',
                'x' => '×',
                'd' => '÷',
                _ => return None,
            };
            let digits = chars[..i].iter().rev().take_while(|c| c.is_ascii_digit()).count();
            // `0x1F` is a number, and the 5 of `a5m3` is part of a name.
            let is_prefix = *c == 'x' && digits == 1 && at(i - 1) == '0';
            let is_name = i > digits && is_latin(at(i - digits - 1));
            (digits > 0 && at(i + 1).is_ascii_digit() && !is_prefix && !is_name).then_some(sign)
        };
        match c {
            '*' if typing.replace_asterisk => out[i] = '×',
            '`' if typing.replace_backtick => out[i] = '+',
            _ if typing.quick_operators => out[i] = quick().unwrap_or(*c),
            _ => {}
        }
    }
    out.into_iter().collect()
}

fn is_latin(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_word_char(c: char) -> bool {
    c.is_alphabetic() || c.is_ascii_digit() || matches!(c, '_' | '²' | '³' | '°')
}

/// Whether the sign at `i` is part of one word or number: `1e-3`, `km/h`,
/// `ton-force`, `UTC+5`, and the minus of `at -5%`.
fn is_in_word(chars: &[char], i: usize, names: &Names) -> bool {
    let sign = chars[i];
    if i == 0 || !matches!(sign, '+' | '-' | '/') {
        return false;
    }
    let next = chars.get(i + 1).copied();
    let word_before = |end: usize| {
        let length = chars[..end].iter().rev().take_while(|c| is_word_char(**c)).count();
        chars[end - length..end].iter().collect::<String>()
    };
    if chars[i - 1] == ' ' {
        let end = chars[..i].iter().rposition(|c| *c != ' ').map_or(0, |k| k + 1);
        let word = word_before(end);
        let is_preposition =
            ["at", "by", "of", "to", "in", "than", "over", "from"].contains(&word.to_lowercase().as_str());
        return sign == '-' && next.is_some_and(|c| c != ' ') && is_preposition && !names.contains(&word);
    }
    let word = word_before(i);
    let before_digit = next.is_none_or(|c| c.is_ascii_digit());
    if sign != '/' && before_digit {
        let mantissa = word.strip_suffix(['e', 'E']).unwrap_or("");
        if !mantissa.is_empty() && mantissa.bytes().all(|b| b.is_ascii_digit()) {
            return true;
        }
    }
    if !word.starts_with(char::is_alphabetic) || names.contains(&word) {
        return false;
    }
    match sign {
        '/' => next != Some(' ') && resolve_token(&word).is_some(),
        _ if word == "UTC" || word == "GMT" => before_digit,
        '-' => word.chars().all(char::is_alphabetic) && next.is_none_or(char::is_alphabetic),
        _ => false,
    }
}

// Spaces

fn space_natural(line: &str, replace_asterisk: bool, names: &Names) -> String {
    let chars: Vec<char> = line.chars().collect();
    let is_operator = |c: char| matches!(c, '+' | '-' | '×' | '÷' | '/' | '^' | '=');
    let is_money = |c: char| matches!(c, '$' | '€' | '£' | '¥' | '₽');
    let starts_value = |c: char| c.is_ascii_digit() || matches!(c, '(' | REFERENCE) || is_money(c);
    let ends_value = |c: char| c.is_ascii_digit() || matches!(c, ')' | '%' | REFERENCE) || is_money(c);
    let is_binary = |sign: char, i: usize| {
        let before = chars[..i].iter().rev().copied().find(|c| *c != ' ');
        let after = chars[i + 1..].iter().copied().find(|c| *c != ' ');
        let Some(before) = before else { return false };
        match (sign, after) {
            // `<=` and `==` stay together.
            ('=', after) => {
                !(matches!(chars[i - 1], '<' | '>' | '!' | '=') || after == Some('=') && chars[i + 1] == '=')
            }
            ('+', _) => !is_operator(before) && before != '(',
            (_, None) => false,
            // `and/or` is prose.
            ('/', Some(after)) => ends_value(before) || starts_value(after),
            ('-', Some(after)) => {
                !is_operator(before)
                    && before != '('
                    && (starts_value(after) || (before.is_ascii_digit() && is_name_letter(after)))
            }
            _ => true,
        }
    };
    let mut out = String::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        let sign = if c == '*' { '×' } else { c };
        let shown = if replace_asterisk { sign } else { c };
        if !is_operator(sign) || !is_binary(sign, i) || is_in_word(&chars, i, names) {
            out.push(shown);
            i += 1;
            continue;
        }
        out.truncate(out.trim_end_matches(' ').len());
        if !out.is_empty() {
            out.push(' ');
        }
        out.push(shown);
        let spaces = chars[i + 1..].iter().take_while(|c| **c == ' ').count();
        i += 1 + spaces;
        match chars.get(i) {
            // A bracket stays as close as it was typed.
            Some('(') => out.extend(std::iter::repeat_n(' ', spaces)),
            Some(_) => out.push(' '),
            None => {}
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Binary,
    /// A sign of the value after it.
    Unary,
    Open,
    Close,
    Percent,
    Text,
    /// Part of a word: keeps its surroundings.
    InWord,
}

struct Piece {
    kind: Kind,
    text: String,
    after_space: bool,
}

fn pieces(line: &str, replace_asterisk: bool, names: &Names) -> Vec<Piece> {
    let chars: Vec<char> = line.chars().collect();
    let mut pieces: Vec<Piece> = Vec::new();
    let mut after_space = false;
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c == ' ' {
            after_space = true;
            i += 1;
            continue;
        }
        let pair: String = chars[i..].iter().take(2).collect();
        let is_first = || {
            pieces.last().is_none_or(|p| matches!(p.kind, Kind::Binary | Kind::Unary | Kind::Open))
        };
        let mut length = 1;
        let kind = match c {
            '+' | '-' | '×' | '÷' | '/' | '^' | '=' | '<' | '>' | '!' | '&' | '|' => {
                if ["<=", ">=", "==", "!=", "&&", "||", "<<", ">>"].contains(&pair.as_str()) {
                    length = 2;
                    Kind::Binary
                } else if is_in_word(&chars, i, names) {
                    Kind::InWord
                } else if c == '!' || (!matches!(c, '=' | '<' | '>' | '&' | '|') && is_first()) {
                    Kind::Unary
                } else {
                    Kind::Binary
                }
            }
            '*' if !replace_asterisk => if is_first() { Kind::Unary } else { Kind::Binary },
            '(' => Kind::Open,
            ')' => Kind::Close,
            '%' => Kind::Percent,
            _ => {
                let is_text = |c: &&char| c.is_alphanumeric() || matches!(c, '.' | '_' | ',');
                length = chars[i..].iter().take_while(is_text).count().max(1);
                Kind::Text
            }
        };
        pieces.push(Piece { kind, text: chars[i..i + length].iter().collect(), after_space });
        after_space = false;
        i += length;
    }
    pieces
}

/// One space around every sign between two values.
fn space_math(line: &str, replace_asterisk: bool, names: &Names) -> String {
    let body = line.trim_start_matches([' ', '\t']);
    let indent = &line[..line.len() - body.len()];
    let body = body.replace('\t', " ");
    let body = if replace_asterisk { body.replace('*', "×") } else { body };
    let pieces = pieces(&body, replace_asterisk, names);
    let has_words = pieces.iter().any(|p| p.kind == Kind::Text && p.text.contains(char::is_alphabetic));
    let mut out = String::new();
    let mut depth = 0usize;
    let mut last_sign = "";
    let mut before = None;
    for (i, piece) in pieces.iter().enumerate() {
        let is_last = i + 1 == pieces.len();
        let mut space = piece.after_space;
        match piece.kind {
            Kind::Binary => {
                space = true;
                if depth == 0 {
                    last_sign = &piece.text;
                }
            }
            Kind::Unary | Kind::Close => space = false,
            Kind::Open => depth += 1,
            Kind::Percent => {
                // `20/200 %` turns the quotient into percent, `20/200%` does not.
                let is_conversion = is_last && !has_words && matches!(last_sign, "/" | "÷");
                space &= is_conversion;
                if !space && before != Some(Kind::Binary) {
                    out.truncate(out.trim_end_matches(' ').len());
                }
            }
            Kind::Text => space &= !matches!(before, Some(Kind::Unary | Kind::Open)),
            Kind::InWord => {}
        }
        if piece.kind == Kind::Close {
            depth = depth.saturating_sub(1);
        }
        if space && !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
        out += &piece.text;
        if piece.kind == Kind::Binary {
            out.push(' ');
        }
        before = Some(piece.kind);
    }
    format!("{indent}{}", out.trim_end_matches(' '))
}

// Digits

fn is_separator(c: char, format: &NumberFormat) -> bool {
    c == format.grouping_separator || (!format.legacy && format.input_grouping.contains(&c))
}

/// Groups the integer digits of every number, also where a group is being
/// typed: `1,0000` becomes `10,000`.
fn group_digits(line: &str, format: &NumberFormat) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let separator = format.grouping_separator;
    let is_separator = |c: char| is_separator(c, format);
    // In `max(1000,2000)` a comma always separates arguments.
    let depth = if format.argument_separator() == separator || (format.legacy && separator == ',') {
        functions::call_context(&chars).depth
    } else {
        Vec::new()
    };
    let is_tail = |c: char| is_latin(c) || c == format.decimal_separator;
    let mut out = String::new();
    let mut copied = 0;
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let first = i;
        while chars.get(i).is_some_and(char::is_ascii_digit) {
            i += 1;
        }
        let before = first.checked_sub(1).map_or(' ', |k| chars[k]);
        if depth.get(first).is_some_and(|d| *d > 0) || is_tail(before) {
            continue;
        }
        let mut start = first;
        if is_separator(before) {
            start -= chars[..first].iter().rev().take_while(|c| c.is_ascii_digit() || is_separator(**c)).count();
            // The space before a number does not belong to it.
            start += chars[start..first].iter().take_while(|c| c.is_whitespace()).count();
            let groups: Vec<_> = chars[start..i].split(|c| is_separator(*c)).map(<[_]>::len).collect();
            let is_number = groups[0] > 0 && groups[1..].iter().all(|size| (1..=4).contains(size));
            if !is_number || start < copied || start.checked_sub(1).is_some_and(|k| is_tail(chars[k])) {
                continue;
            }
        }
        let digits: String = chars[start..i].iter().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() < 4 {
            continue;
        }
        let grouped = crate::format::group(&digits, separator);
        if !grouped.chars().eq(chars[start..i].iter().copied()) {
            out.extend(&chars[copied..start]);
            out += &grouped;
            copied = i;
        }
    }
    out.extend(&chars[copied..]);
    (out != line).then_some(out)
}

/// `2,026 - 01 - 05T` was a date all along: gives back `2026-01-05T`.
fn restored_timestamp(line: &str, format: &NumberFormat) -> Option<String> {
    let body = line.trim_start_matches([' ', '\t']);
    let is_separator = |c: char| c == format.grouping_separator || format.input_grouping.contains(&c);
    let at = body.find(['T', 't'])?;
    let date: String = body[..at].chars().filter(|c| *c != ' ' && !is_separator(*c)).collect();
    let is_date = date.len() == 10
        && date.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
    let next = body[at + 1..].chars().next();
    (is_date && next.is_none_or(|c| c.is_ascii_digit()))
        .then(|| format!("{}{date}{}", &line[..line.len() - body.len()], &body[at..]))
}

// Changes

/// One replacement in a text. Positions count UTF-16 units, as the window does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub from: usize,
    pub to: usize,
    pub insert: String,
}

/// The small changes between a line and its formatted text, so the caret and
/// the links on it stay where they are.
pub fn edits(before: &str, after: &str) -> Vec<Edit> {
    let is_filler = |c: char| matches!(c, ' ' | '\t' | ',' | '.' | '\'' | '\u{2019}' | '\u{a0}' | '\u{202f}');
    let mut edits: Vec<Edit> = Vec::new();
    let mut old = before.chars().peekable();
    let mut new = after.chars().peekable();
    let mut at = 0;
    loop {
        let (remove, insert) = match (old.peek().copied(), new.peek().copied()) {
            (None, None) => return edits,
            (Some(a), Some(b)) if a == b => {
                at += a.len_utf16();
                old.next();
                new.next();
                continue;
            }
            (Some(a), None) => (Some(a), None),
            (None, Some(b)) => (None, Some(b)),
            (Some(a), Some(b)) if is_filler(a) && !is_filler(b) => (Some(a), None),
            (Some(a), Some(b)) if is_filler(b) && !is_filler(a) => (None, Some(b)),
            (a, b) => (a, b),
        };
        let from = at;
        if remove.is_some() {
            old.next();
            at += remove.map_or(0, char::len_utf16);
        }
        if insert.is_some() {
            new.next();
        }
        match edits.last_mut().filter(|edit| edit.to == from) {
            Some(edit) => {
                edit.to = at;
                edit.insert.extend(insert);
            }
            None => edits.push(Edit { from, to: at, insert: insert.into_iter().collect() }),
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::dates::Date;
    use crate::names::Value;
    use crate::rates::Rates;
    use crate::region::{NumberRegion, RegionalPreferences};
    use crate::units::UnitContext;

    const ALL: Typing = Typing {
        pad_operators: true,
        replace_asterisk: true,
        replace_backtick: true,
        quick_operators: true,
        group_numbers: true,
    };

    fn format(line: &str, typing: Typing, region: Option<NumberRegion>) -> String {
        let preferences = region.map(|region| RegionalPreferences { region, ..Default::default() });
        let format = NumberFormat::resolve(preferences.as_ref(), (".", ","));
        let context = Context {
            format: &format,
            units: &UnitContext::default(),
            rates: &Rates::default(),
            financial: None,
            today: Date::new(2026, 1, 5),
            random: None,
            local_units: None,
            decimal_places: 10,
            temporal: None,
            weather: None,
            geo: None,
        };
        let mut names = Names::default();
        names.set("net pay", Value::plain(5.0));
        names.set("km", Value::plain(5.0));
        format_line(line, &typing, &names, &context).unwrap_or_else(|| line.to_owned())
    }

    #[test]
    fn formats_while_typing() {
        for (typed, text) in [
            ("1+1", "1 + 1"),
            ("5*1000", "5 × 1,000"),
            ("5`5", "5 + 5"),
            ("5p5", "5 + 5"),
            ("10x5", "10 × 5"),
            ("0x1F", "0x1F"),
            ("a5m3", "a5m3"),
            ("x=-5", "x = -5"),
            ("1e-3+1", "1e-3 + 1"),
            ("60 km/h", "60 km/h"),
            ("$5+$1000", "$5 + $1,000"),
            ("20/200 %", "20 / 200 %"),
            ("max(1000,2000)", "max(1000,2000)"),
            ("1,0000+1", "10,000 + 1"),
            ("// 2026-1000", "// 2026-1000"),
            ("# 1000+1", "# 1000+1"),
            ("tea and/or milk $5+$2", "tea and/or milk $5 + $2"),
            ("2,026 - 01 - 05T", "2026-01-05T"),
            ("total last 1000", "total last 1000"),
            ("3<=4", "3<=4"),
            ("net pay*2", "net pay × 2"),
            ("1.23456+2", "1.23456 + 2"),
        ] {
            assert_eq!(format(typed, ALL, None), text);
            // At rest after one pass.
            assert_eq!(format(text, ALL, None), text);
        }
        let east = Some(NumberRegion::EasternEurope);
        assert_eq!(format("1000*1,5", ALL, east), "1\u{a0}000 × 1,5");
        assert_eq!(format("5*10000+5p5", ALL, east), "5 × 10\u{a0}000 + 5 + 5");
        assert_eq!(format("5 × 10000 + 5 + 5", ALL, east), "5 × 10\u{a0}000 + 5 + 5");
        assert_eq!(format("max(1000; 2)", ALL, east), "max(1\u{a0}000; 2)");
        let none = Typing { pad_operators: false, replace_asterisk: false, replace_backtick: false, quick_operators: false, group_numbers: false };
        assert_eq!(format("5*1000+5p5", none, None), "5*1000+5p5");
        assert_eq!(format("5*1000", Typing { pad_operators: true, ..none }, None), "5 * 1000");
    }

    #[test]
    fn formats_lines_with_the_names_above() {
        let format = NumberFormat::legacy();
        let context = Context {
            format: &format,
            units: &UnitContext::default(),
            rates: &Rates::default(),
            financial: None,
            today: Date::new(2026, 1, 5),
            random: None,
            local_units: None,
            decimal_places: 10,
            temporal: None,
            weather: None,
            geo: None,
        };
        let content = "a b = \u{fffc}\n1+1\na b*\u{fffc}";
        let edits = format_lines(content, &[2], &ALL, &mut Names::default(), &context);
        assert_eq!(edits, [Edit { from: 15, to: 16, insert: " × ".into() }]);
        let context = Context { format: &format, ..context };
        assert!(format_lines(content, &[], &ALL, &mut Names::default(), &context).is_empty());
    }

    #[test]
    fn finds_small_changes() {
        let edit = |from, to, insert: &str| Edit { from, to, insert: insert.into() };
        assert_eq!(edits("5*1000", "5 × 1,000"), [edit(1, 2, " × "), edit(3, 3, ",")]);
        assert_eq!(edits("1,0000", "10,000"), [edit(1, 2, ""), edit(3, 3, ",")]);
        assert_eq!(edits("a  ", "a"), [edit(1, 3, "")]);
        for (a, b) in [("1 000+2", "1\u{a0}000 + 2"), ("🙂 5+5", "🙂 5 + 5"), ("", "x"), ("5p5 *3", "5 + 5 × 3")] {
            let mut units: Vec<u16> = a.encode_utf16().collect();
            for edit in edits(a, b).iter().rev() {
                units.splice(edit.from..edit.to, edit.insert.encode_utf16());
            }
            assert_eq!(String::from_utf16_lossy(&units), b);
        }
    }
}
