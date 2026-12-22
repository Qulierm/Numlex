//! Named values: what `rent = $900` leaves for the lines below.

use crate::functions;
use crate::number::{NumericKind, Rational};
use crate::parser::Scalar;
use crate::text::{self, fold, has_arithmetic};
use crate::units::Quantity;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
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
    is_simple: bool,
}

/// Names in the order they were assigned; `Rent` and `rent` are one name.
/// Every line copies them for a trial, so copies share their entries until
/// one of them changes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Names {
    table: Arc<Table>,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Table {
    entries: Vec<Entry>,
    index: HashMap<String, usize>,
    /// Entries by their first word, in the order they were assigned.
    first_words: HashMap<String, Vec<usize>>,
}

/// What a name is worth to one evaluator, if anything.
type Read = fn(&Value) -> Option<Scalar>;

/// Values by exact spelling: some of the names, and what was added for one line.
#[derive(Clone, Default)]
pub struct Variables<'a> {
    names: Option<(&'a Names, Read)>,
    added: HashMap<String, Scalar>,
}

impl Variables<'_> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, word: &str) -> Option<Scalar> {
        self.added.get(word).copied().or_else(|| {
            let (names, read) = self.names?;
            read(&names.get(word).filter(|e| e.name == word)?.value)
        })
    }

    pub fn contains_key(&self, word: &str) -> bool {
        self.get(word).is_some()
    }

    pub fn insert(&mut self, name: String, value: Scalar) {
        self.added.insert(name, value);
    }
}

impl Extend<(String, Scalar)> for Variables<'_> {
    fn extend<T: IntoIterator<Item = (String, Scalar)>>(&mut self, values: T) {
        self.added.extend(values);
    }
}

impl FromIterator<(String, Scalar)> for Variables<'_> {
    fn from_iter<T: IntoIterator<Item = (String, Scalar)>>(values: T) -> Self {
        Variables { names: None, added: values.into_iter().collect() }
    }
}

/// One form for every spacing and case of a name.
pub fn key(name: &str) -> String {
    fold(&name.split_whitespace().collect::<Vec<_>>().join(" "))
}

impl Names {
    pub fn entries(&self) -> &[Entry] {
        &self.table.entries
    }

    pub fn get(&self, name: &str) -> Option<&Entry> {
        self.table.index.get(&key(name)).map(|&i| &self.table.entries[i])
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
        let words: Vec<String> = name.split_whitespace().map(fold).collect();
        let first = words.first().cloned();
        let entry = Entry { name: name.to_owned(), value, is_constant, words, is_simple: is_simple(name) };
        let table = Arc::make_mut(&mut self.table);
        let next = table.entries.len();
        let i = *table.index.entry(key(name)).or_insert(next);
        if i < next {
            // The same key has the same words.
            table.entries[i] = entry;
            return;
        }
        table.entries.push(entry);
        if let Some(first) = first {
            table.first_words.entry(first).or_default().push(i);
        }
    }

    /// Some names take more than the plain tokenizer reads.
    pub fn has_compound(&self) -> bool {
        self.table.entries.iter().any(|e| !e.is_simple)
    }

    /// Scalars with their kinds and booleans, by exact spelling.
    pub fn variables(&self) -> Variables<'_> {
        self.table(|value| match value {
            Value::Scalar { value, kind, .. } if value.is_finite() => Some(Scalar::Number(*value, *kind)),
            Value::Bool(b) => Some(Scalar::Bool(*b)),
            _ => None,
        })
    }

    pub fn scalars(&self) -> Variables<'_> {
        self.table(|value| match value {
            Value::Scalar { value, .. } if value.is_finite() => Some(Scalar::plain(*value)),
            _ => None,
        })
    }

    pub fn table(&self, read: Read) -> Variables<'_> {
        Variables { names: Some((self, read)), added: HashMap::new() }
    }

    /// The names used on a line, longest first at each position. A name that
    /// is also a function stays a function in front of a bracket.
    pub fn find(&self, line: &str) -> Vec<Match<'_>> {
        let mut found = Vec::new();
        if self.table.entries.is_empty() {
            return found;
        }
        let mut skip_to = 0;
        let mut before = None;
        for (start, c) in line.char_indices() {
            let glued = before.replace(c).is_some_and(|b| b != '_' && is_word_char(b));
            if start < skip_to || glued || !is_name_letter(c) {
                continue;
            }
            let rest = &line[start..];
            let first = &rest[..rest.find(|c| !is_word_char(c)).unwrap_or(rest.len())];
            let known = self.table.first_words.get(&fold(first)).map_or(&[][..], Vec::as_slice);
            let entries = known.iter().map(|&i| &self.table.entries[i]);
            let ends = entries.filter_map(|e| Some((e.match_at(line, start)?, e)));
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
    pub fn bind(&self, line: &str, read: Read) -> (String, Variables<'_>) {
        let mut variables = self.table(read);
        let mut text = line.to_owned();
        for (i, m) in self.find(line).iter().enumerate().rev() {
            variables.extend(read(&m.entry.value).map(|v| (placeholder(i), v)));
            text.replace_range(m.range.clone(), &placeholder(i));
        }
        (text, variables)
    }

    pub fn uses_compound(&self, line: &str) -> bool {
        self.has_compound() && self.find(line).iter().any(|m| !m.entry.is_simple)
    }

    /// Whether the line needs the named lane rather than plain arithmetic.
    pub fn uses_typed(&self, line: &str) -> bool {
        self.find(line).iter().any(|m| {
            m.entry.is_constant
                || !m.entry.is_simple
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

#[cfg(test)]
mod tests {
    use super::*;

    fn found(names: &Names, line: &str) -> Vec<String> {
        names.find(line).iter().map(|m| m.entry.name.clone()).collect()
    }

    #[test]
    fn the_longest_name_is_found_in_any_case() {
        let mut names = Names::default();
        for name in ["monthly", "monthly rent", "Monthly Rent Total", "rent"] {
            names.set(name, Value::plain(1.0));
        }
        assert_eq!(found(&names, "MONTHLY  rent + Rent"), ["monthly rent", "rent"]);
        assert_eq!(found(&names, "monthly rents"), ["monthly"]);
        assert_eq!(found(&names, "monthly rent total"), ["Monthly Rent Total"]);
    }

    #[test]
    fn a_copy_does_not_change_the_original() {
        let mut names = Names::default();
        names.set("rent", Value::plain(1.0));
        let mut copy = names.clone();
        copy.set("Rent", Value::plain(2.0));
        copy.set("tax", Value::plain(3.0));
        assert_eq!((names.entries().len(), copy.entries().len()), (1, 2));
        // Arithmetic reads the exact spelling only.
        assert_eq!(names.variables().get("rent"), Some(Scalar::plain(1.0)));
        assert_eq!(copy.variables().get("rent"), None);
        assert_eq!(copy.variables().get("Rent"), Some(Scalar::plain(2.0)));
    }
}
