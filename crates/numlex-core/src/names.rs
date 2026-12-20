//! Named values: what `rent = $900` leaves for the lines below.

use crate::functions;
use crate::number::{NumericKind, Rational};
use crate::parser::{Scalar, Variables};
use crate::text::{self, fold, has_arithmetic};
use crate::units::Quantity;
use std::collections::HashMap;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Scalar { value: f64, kind: NumericKind, fraction: Option<Rational> },
    Money { value: f64, code: String },
    Bool(bool),
    Quantity(Quantity),
    Integer { value: i64, radix: u32 },
}

impl Value {
    pub fn plain(value: f64) -> Value {
        Value::Scalar { value, kind: NumericKind::Plain, fraction: None }
    }

    /// The bare number behind a scalar or an amount of money.
    pub fn amount(&self) -> Option<f64> {
        match self {
            Value::Scalar { value, .. } | Value::Money { value, .. } if value.is_finite() => Some(*value),
            _ => None,
        }
    }

    /// The number or boolean a logical expression sees.
    pub fn logical(&self) -> Option<Scalar> {
        match self {
            Value::Scalar { value, .. } if value.is_finite() => Some(Scalar::plain(*value)),
            Value::Bool(b) => Some(Scalar::Bool(*b)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The name as the user wrote it.
    pub name: String,
    pub value: Value,
    pub is_constant: bool,
    words: Vec<String>,
}

/// Names in the order they were assigned; `Rent` and `rent` are one name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Names {
    entries: Vec<Entry>,
    index: HashMap<String, usize>,
}

/// One form for every spacing and case of a name.
pub fn key(name: &str) -> String {
    fold(&name.split_whitespace().collect::<Vec<_>>().join(" "))
}

impl Names {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn get(&self, name: &str) -> Option<&Entry> {
        self.index.get(&key(name)).map(|&i| &self.entries[i])
    }

    pub fn contains(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    pub fn is_constant(&self, name: &str) -> bool {
        self.get(name).is_some_and(|e| e.is_constant)
    }

    pub fn set(&mut self, name: &str, value: Value) {
        self.store(name, value, self.is_constant(name));
    }

    pub fn set_constant(&mut self, name: &str, value: Value) {
        self.store(name, value, true);
    }

    fn store(&mut self, name: &str, value: Value, is_constant: bool) {
        let words = name.split_whitespace().map(fold).collect();
        let entry = Entry { name: name.to_owned(), value, is_constant, words };
        let next = self.entries.len();
        let i = *self.index.entry(key(name)).or_insert(next);
        if i == next { self.entries.push(entry) } else { self.entries[i] = entry }
    }

    /// Some names take more than the plain tokenizer reads.
    pub fn has_compound(&self) -> bool {
        self.entries.iter().any(|e| !is_simple(&e.name))
    }

    /// Scalars with their kinds and booleans, by exact spelling.
    pub fn variables(&self) -> Variables {
        self.table(|value| match value {
            Value::Scalar { value, kind, .. } if value.is_finite() => Some(Scalar::Number(*value, *kind)),
            Value::Bool(b) => Some(Scalar::Bool(*b)),
            _ => None,
        })
    }

    pub fn scalars(&self) -> Variables {
        self.table(|value| match value {
            Value::Scalar { value, .. } if value.is_finite() => Some(Scalar::plain(*value)),
            _ => None,
        })
    }

    pub fn table(&self, read: impl Fn(&Value) -> Option<Scalar>) -> Variables {
        self.entries.iter().filter_map(|e| Some((e.name.clone(), read(&e.value)?))).collect()
    }

    /// The names used on a line, longest first at each position. A name that
    /// is also a function stays a function in front of a bracket.
    pub fn find(&self, line: &str) -> Vec<Match<'_>> {
        let mut found = Vec::new();
        if self.entries.is_empty() {
            return found;
        }
        let mut skip_to = 0;
        let mut before = None;
        for (start, c) in line.char_indices() {
            let glued = before.replace(c).is_some_and(|b| b != '_' && is_word_char(b));
            if start < skip_to || glued || !is_name_letter(c) {
                continue;
            }
            let ends = self.entries.iter().filter_map(|e| Some((e.match_at(line, start)?, e)));
            // The first of equally long names wins.
            let Some((end, entry)) = ends.reduce(|a, b| if b.0 > a.0 { b } else { a }) else { continue };
            let is_call = line[end..].trim_start_matches([' ', '\t']).starts_with('(');
            if is_call && functions::is_known(&entry.name) {
                continue;
            }
            found.push(Match { range: start..end, entry });
            skip_to = end;
        }
        found
    }

    /// Replaces every name by a placeholder the tokenizer reads as one word,
    /// and returns the values both spellings stand for.
    pub fn bind(&self, line: &str, read: impl Fn(&Value) -> Option<Scalar>) -> (String, Variables) {
        let mut variables = self.table(&read);
        let mut text = line.to_owned();
        for (i, m) in self.find(line).iter().enumerate().rev() {
            variables.extend(read(&m.entry.value).map(|v| (placeholder(i), v)));
            text.replace_range(m.range.clone(), &placeholder(i));
        }
        (text, variables)
    }

    pub fn uses_compound(&self, line: &str) -> bool {
        self.has_compound() && self.find(line).iter().any(|m| !is_simple(&m.entry.name))
    }

    /// Whether the line needs the named lane rather than plain arithmetic.
    pub fn uses_typed(&self, line: &str) -> bool {
        self.find(line).iter().any(|m| {
            m.entry.is_constant
                || !is_simple(&m.entry.name)
                || match m.entry.value {
                    Value::Money { .. } => has_arithmetic(line),
                    Value::Bool(_) => crate::logic::has_boolean_shape(line, self),
                    _ => false,
                }
        })
    }
}

impl Entry {
    /// The end of this name if it stands at byte `start`.
    fn match_at(&self, line: &str, start: usize) -> Option<usize> {
        let mut end = start;
        for word in &self.words {
            let rest = line[end..].trim_start_matches([' ', '\t']);
            let length = rest.find(|c| !is_word_char(c)).unwrap_or(rest.len());
            if fold(&rest[..length]) != *word {
                return None;
            }
            end = line.len() - rest.len() + length;
        }
        (end > start).then_some(end)
    }
}

pub struct Match<'a> {
    pub range: Range<usize>,
    pub entry: &'a Entry,
}

/// Starts with a letter no name may use.
const PLACEHOLDER: char = '\u{400}';

pub fn placeholder(index: usize) -> String {
    format!("{PLACEHOLDER}{index}")
}

pub fn is_name_letter(c: char) -> bool {
    c.is_alphabetic() && c != PLACEHOLDER && u32::from(c) <= 0xffff
}

fn is_word_char(c: char) -> bool {
    is_name_letter(c) || c.is_ascii_digit() || c == '_' || ('\u{300}'..='\u{36f}').contains(&c)
}

/// A name of letters, digits and `_`.
pub(crate) fn is_simple(name: &str) -> bool {
    let letter = |g: &str| g.starts_with(is_name_letter);
    let digit = |g: &str| g.len() == 1 && g.starts_with(|c: char| c.is_ascii_digit());
    let mut graphemes = name.graphemes(true);
    graphemes.next().is_some_and(|g| g == "_" || letter(g))
        && graphemes.all(|g| g == "_" || letter(g) || digit(g))
}

/// The name an assignment may use: up to six words, each starting with a
/// letter. Spaces are collapsed.
pub fn assignable(text: &str) -> Option<String> {
    let text = text::trim(text);
    let words: Vec<&str> = text.split_whitespace().collect();
    let fits = (1..=6).contains(&words.len()) && text.graphemes(true).count() <= 40;
    let is_word = |word: &&str| {
        word.graphemes(true).count() <= 24
            && word.starts_with(char::is_alphabetic)
            && word.graphemes(true).all(|g| match g.as_bytes() {
                [b] => b.is_ascii_alphanumeric() || *b == b'_',
                _ => g.starts_with(is_name_letter),
            })
    };
    (fits && words.iter().all(is_word)).then(|| words.join(" "))
}

/// `[A-Za-z_]` and word characters, or any single assignable word.
pub fn is_identifier(name: &str) -> bool {
    is_latin_identifier(name) || (!name.contains(char::is_whitespace) && assignable(name).is_some())
}

pub fn is_latin_identifier(name: &str) -> bool {
    text::words(name).first() == Some(&(0..name.len())) && !name.is_empty()
}
