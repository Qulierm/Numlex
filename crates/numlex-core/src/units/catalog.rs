//! Unit lookup: single words, SI prefixes, powers and expressions.

use super::data::UNITS;
use super::{Family, Unit, UnitDef, UnitKind};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

/// The spelling used for lookup: one micro sign, `*` and `/` for the dots
/// and slashes, `^2` for superscripts, single spaces. Case is kept, because
/// `MB` and `Mb` are different units.
pub fn normalize(s: &str) -> Cow<'_, str> {
    if s.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.nfc() {
        let c = match c {
            ' ' | '\t' => {
                space = true;
                continue;
            }
            '\u{3bc}' => '\u{b5}',
            '\u{b7}' | '\u{d7}' => '*',
            '\u{f7}' => '/',
            _ => c,
        };
        let operator = |c: char| matches!(c, '/' | '*' | '^' | '²' | '³');
        if space && !operator(c) && !out.is_empty() && !out.ends_with(['/', '*', '^']) {
            out.push(' ');
        }
        space = false;
        match c {
            '²' => out.push_str("^2"),
            '³' => out.push_str("^3"),
            _ => out.push(c),
        }
    }
    // `in.` is `in`.
    if !space && out.chars().nth(1).is_some() && out.ends_with('.') {
        out.pop();
        out.truncate(out.trim_end_matches(' ').len());
    }
    Cow::Owned(out)
}

/// Units by name. A name without regard to case counts only when a single
/// unit owns it: `mb` could be `MB` or `Mb`, so it is neither.
#[derive(Default)]
struct Index {
    exact: HashMap<String, &'static UnitDef>,
    folded: HashMap<String, Option<&'static UnitDef>>,
}

impl Index {
    fn add(&mut self, name: &str, unit: &'static UnitDef) {
        let name = normalize(name).into_owned();
        self.folded
            .entry(name.to_lowercase())
            .and_modify(|owner| {
                if owner.is_some_and(|u| u.id != unit.id) {
                    *owner = None;
                }
            })
            .or_insert(Some(unit));
        self.exact.entry(name).or_insert(unit);
    }

    fn exact(&self, name: &str) -> Option<&'static UnitDef> {
        self.exact.get(name).copied()
    }

    fn folded(&self, name: &str) -> Option<&'static UnitDef> {
        self.folded.get(&name.to_lowercase()).copied().flatten()
    }
}

struct Catalog {
    aliases: Index,
    labels: Index,
    /// Aliases made of several words or operators: `nautical mile`, `L/100km`.
    phrases: HashMap<String, &'static UnitDef>,
}

static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    let (mut aliases, mut labels) = (Index::default(), Index::default());
    let mut phrases = HashMap::new();
    for unit in UNITS {
        labels.add(unit.label, unit);
        for alias in unit.aliases {
            aliases.add(alias, unit);
            if alias.contains([' ', '/', '*', '-']) {
                phrases.insert(normalize(alias).into_owned(), unit);
            }
        }
    }
    Catalog { aliases, labels, phrases }
});

/// Every unit in registration order.
pub fn all() -> &'static [UnitDef] {
    UNITS
}

/// Decibels are not deci-bytes.
const NOT_PREFIXED: &[&str] = &["dB", "dBm", "dBV", "dBW"];

fn prefix_factor(prefix: char) -> Option<f64> {
    Some(match prefix {
        'p' => 1e-12,
        'n' => 1e-9,
        'µ' => 1e-6,
        'm' => 1e-3,
        'c' => 1e-2,
        'd' => 1e-1,
        'k' | 'K' => 1e3,
        'M' => 1e6,
        'G' => 1e9,
        'T' => 1e12,
        'P' => 1e15,
        _ => return None,
    })
}

/// One word: `km`, `miles`, `cm3`.
pub fn resolve_token(raw: &str) -> Option<Unit> {
    match resolve_word(raw)? {
        Word::Known(def) => Some(def.into()),
        Word::Derived(unit) => Some(unit),
    }
}

pub(super) enum Word {
    Known(&'static UnitDef),
    /// A prefix or a power of a known unit.
    Derived(Unit),
}

pub(super) fn resolve_word(raw: &str) -> Option<Word> {
    let word = normalize(raw);
    let length = word.chars().count();
    if length == 0 || length > 24 || NOT_PREFIXED.contains(&&*word) {
        return None;
    }
    let known = |def: &'static UnitDef| Some(Word::Known(def));
    if let Some(def) = exact_or_plural(&word) {
        return known(def);
    }
    if let Some((base, power)) = glued_power(&word) {
        if let Some(base) = resolve_base(base) {
            if base.is_linear() && base.family == Family::None && base.to_base() > 0.0 {
                return raise(&base, power).map(Word::Derived);
            }
        }
    }
    if let Some((prefix, def)) = split_prefix(&word) {
        return with_prefix(prefix, def).map(Word::Derived);
    }
    let Catalog { aliases, labels, .. } = &*CATALOG;
    known(aliases.folded(&word).or_else(|| labels.exact(&word)).or_else(|| labels.folded(&word))?)
}

fn exact_or_plural(word: &str) -> Option<&'static UnitDef> {
    let aliases = &CATALOG.aliases;
    aliases.exact(word).or_else(|| {
        let singular = word.strip_suffix('s').filter(|s| s.chars().nth(1).is_some())?;
        aliases.exact(singular)
    })
}

/// The unit a glued power applies to, which may carry a prefix (`cm3`) but
/// not another power.
fn resolve_base(word: &str) -> Option<Unit> {
    if let Some(def) = exact_or_plural(word).or_else(|| CATALOG.aliases.folded(word)) {
        return Some(def.into());
    }
    let (prefix, def) = split_prefix(word)?;
    with_prefix(prefix, def)
}

fn split_prefix(word: &str) -> Option<(char, &'static UnitDef)> {
    let prefix = word.chars().next()?;
    prefix_factor(prefix)?;
    let def = CATALOG.aliases.exact(&normalize(&word[prefix.len_utf8()..]))?;
    def.prefixes.contains(&&*prefix.encode_utf8(&mut [0; 4])).then_some((prefix, def))
}

fn with_prefix(prefix: char, def: &UnitDef) -> Option<Unit> {
    let UnitKind::Factor(dims, factor) = def.kind else { return None };
    let factor = positive(factor * prefix_factor(prefix)?)?;
    Some(Unit::linear(dims, factor, def.family, format!("{prefix}{}", def.label)))
}

fn glued_power(word: &str) -> Option<(&str, i8)> {
    let (base, power) = match word.strip_suffix('2') {
        Some(base) => (base, 2),
        None => (word.strip_suffix('3')?, 3),
    };
    let starts_with_letter = base.chars().next()?.is_alphabetic();
    (starts_with_letter && base.chars().nth(1).is_some()).then_some((base, power))
}

fn raise(base: &Unit, power: i8) -> Option<Unit> {
    let factor = positive(base.to_base().powf(f64::from(power)))?;
    Some(Unit::linear(base.dims().power(power)?, factor, Family::None, power_label(&base.label, power)))
}

pub(super) fn power_label(label: &str, power: i8) -> String {
    format!("{label}{}", if power == 2 { '²' } else { '³' })
}

pub(super) fn positive(factor: f64) -> Option<f64> {
    (factor.is_finite() && factor > 0.0).then_some(factor)
}

/// Reads back a unit as shown next to an answer.
pub fn resolve_label(label: &str) -> Option<Unit> {
    let text = normalize(label);
    if text.is_empty() {
        return None;
    }
    let labels = &CATALOG.labels;
    match labels.exact(&text).or_else(|| labels.folded(&text)) {
        Some(def) => Some(def.into()),
        None => resolve_expression(label),
    }
}

/// `km/h`, `kg*m^2`, `L per (100 km)`. Temperatures, currencies and fuel
/// economy stand alone.
pub fn resolve_expression(raw: &str) -> Option<Unit> {
    let text: Vec<char> = normalize(raw).chars().collect();
    if text.is_empty() || text.len() > 40 {
        return None;
    }
    let mut scanner = Scanner { text: &text, pos: 0 };
    let unit = scanner.expression(0)?;
    (scanner.pos == text.len()).then_some(unit)
}

struct Scanner<'a> {
    text: &'a [char],
    pos: usize,
}

impl Scanner<'_> {
    fn peek(&mut self) -> Option<char> {
        while self.text.get(self.pos) == Some(&' ') {
            self.pos += 1;
        }
        self.text.get(self.pos).copied()
    }

    fn eat(&mut self, c: char) -> bool {
        let found = self.peek() == Some(c);
        self.pos += usize::from(found);
        found
    }

    /// The denominator groups to the right: `a/b/c` is `a/(b/c)`.
    fn expression(&mut self, depth: usize) -> Option<Unit> {
        if depth > 2 {
            return None;
        }
        let above = self.term(depth)?;
        if !self.eat('/') && !self.eat_per() {
            return Some(above);
        }
        let below = self.expression(depth + 1)?;
        let (UnitKind::Factor(a, fa), UnitKind::Factor(b, fb)) = (above.kind, below.kind) else {
            return None;
        };
        let label = if below.label.contains('·') {
            format!("{}/({})", above.label, below.label)
        } else {
            format!("{}/{}", above.label, below.label)
        };
        let name = format!("{}/{}", above.name, below.name);
        // B/s stays data, J/s never becomes watts.
        Some(Unit { name, ..Unit::linear(a.minus(b)?, positive(fa / fb)?, above.family, label) })
    }

    fn eat_per(&mut self) -> bool {
        self.peek();
        let rest = &self.text[self.pos..];
        let per = rest.len() >= 3 && rest[..3].iter().collect::<String>().eq_ignore_ascii_case("per");
        let found = per && rest.get(3).is_none_or(|&c| is_boundary(c));
        self.pos += if found { 3 } else { 0 };
        found
    }

    fn term(&mut self, depth: usize) -> Option<Unit> {
        let mut left = self.atom(depth)?;
        while self.eat('*') {
            let right = self.atom(depth)?;
            let (UnitKind::Factor(a, fa), UnitKind::Factor(b, fb)) = (left.kind, right.kind) else {
                return None;
            };
            let family = match (left.family, right.family) {
                (Family::None, f) | (f, Family::None) => f,
                (f, g) if f == g => f,
                _ => return None,
            };
            let label = format!("{}·{}", left.label, right.label);
            let name = format!("{}*{}", left.name, right.name);
            left = Unit { name, ..Unit::linear(a.plus(b)?, positive(fa * fb)?, family, label) };
        }
        Some(left)
    }

    fn atom(&mut self, depth: usize) -> Option<Unit> {
        if self.eat('(') {
            let inner = self.expression(depth + 1)?;
            return self.eat(')').then_some(inner);
        }
        let unit = match self.phrase() {
            Some(def) => def.into(),
            None => self.word()?,
        };
        if !self.eat('^') {
            return Some(unit);
        }
        let power = match self.peek()? {
            '2' => 2,
            '3' => 3,
            _ => return None,
        };
        self.pos += 1;
        let UnitKind::Factor(dims, factor) = unit.kind else { return None };
        let factor = positive(factor.powf(f64::from(power)))?;
        let name = format!("{}^{power}", unit.label);
        let label = power_label(&unit.label, power);
        Some(Unit { name, ..Unit::linear(dims.power(power)?, factor, unit.family, label) })
    }

    /// The longest phrase at this position, or a label that takes up the rest
    /// of the text.
    fn phrase(&mut self) -> Option<&'static UnitDef> {
        self.peek();
        let rest = &self.text[self.pos..];
        for length in (2..=rest.len().min(40)).rev() {
            let piece: String = rest[..length].iter().collect();
            let name = normalize(&piece);
            let whole = length == rest.len();
            let label = || whole.then(|| CATALOG.labels.exact(&name)).flatten();
            let Some(def) = CATALOG.phrases.get(&*name).copied().or_else(label) else { continue };
            let ends = |i: usize| rest.get(i).is_none_or(|&c| is_boundary(c));
            if ends(length) {
                self.pos += length;
                return Some(def);
            }
            if rest[length] == 's' && ends(length + 1) {
                self.pos += length + 1;
                return Some(def);
            }
        }
        None
    }

    fn word(&mut self) -> Option<Unit> {
        self.peek();
        let part = |c: &&char| c.is_alphabetic() || c.is_numeric() || matches!(c, '°' | '_');
        let word: String = self.text[self.pos..].iter().take_while(part).collect();
        self.pos += word.chars().count();
        resolve_token(&word)
    }
}

fn is_boundary(c: char) -> bool {
    matches!(c, ' ' | '/' | '*' | '^' | '(' | ')')
}
