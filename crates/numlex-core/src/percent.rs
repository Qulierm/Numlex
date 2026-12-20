//! Percent phrases: `20% off $50`, `15 is what % of 60`, `2 to 3 as x`.

use crate::answer::Answer;
use crate::line::Context;
use crate::mixed;
use crate::money::{self, Money};
use crate::names::{is_name_letter, Names, Value};
use crate::number::{NumericKind, Rational};
use crate::parser::{evaluate_operand, OperandShape};
use crate::rates::Rates;
use crate::region::NumberFormat;
use crate::text::{is_mark, is_number, trim};
use crate::tokenizer::exponent_end;
use crate::units::UnitContext;

const KEYWORDS: &[&str] = &[
    "of", "on", "off", "is", "what", "as", "a", "to", "percent", "percentage", "fraction",
    "multiple", "multiplier", "x", "if",
];

#[derive(Debug, Clone, PartialEq)]
struct Piece {
    text: String,
    /// The word in lower case; `None` for a run of numbers and signs.
    word: Option<String>,
}

impl Piece {
    fn span(text: &str) -> Piece {
        Piece { text: text.into(), word: None }
    }

    fn is_word(&self, word: &str) -> bool {
        self.word.as_deref() == Some(word)
    }

    /// Whether this run goes on with the operand before it.
    fn extends_operand(&self) -> bool {
        let first = trim(&self.text).chars().next();
        self.word.is_none() && first.is_some_and(|c| is_number(c) || "+-/*÷×%^()[]{}$€£".contains(c))
    }
}

fn pieces(line: &str) -> Vec<Piece> {
    let chars: Vec<char> = line.chars().collect();
    let text = |range: std::ops::Range<usize>| chars[range].iter().collect::<String>();
    let mut found = Vec::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        let start = i;
        if c == ' ' {
            i += 1;
        } else if is_name_letter(c) {
            while chars.get(i).is_some_and(|&c| is_name_letter(c) || c.is_ascii_digit() || is_mark(c)) {
                i += 1;
            }
            let word = text(start..i);
            found.push(Piece { word: Some(word.to_lowercase()), text: word });
        } else {
            while let Some(&c) = chars.get(i).filter(|c| **c != ' ') {
                if !is_name_letter(c) {
                    i += 1;
                } else if let Some(end) =
                    (i > start && is_number(chars[i - 1])).then(|| exponent_end(&chars, i)).flatten()
                {
                    i = end;
                } else {
                    break;
                }
            }
            if trim(&text(start..i)).is_empty() {
                continue;
            }
            // `2x` is one operand.
            if chars.get(i) == Some(&'x') && is_number(c) {
                i += 1;
            }
            let span = text(start..i);
            match span.strip_suffix(',') {
                Some(head) if !head.is_empty() && !head.contains(',') => {
                    found.extend([Piece::span(head), Piece::span(",")]);
                }
                _ => found.push(Piece::span(&span)),
            }
        }
    }
    found
}

#[derive(Debug, Clone, Copy)]
enum Slot {
    Word(&'static str),
    Operand,
    /// `%`, `percent` or `percentage`.
    Percent,
    /// `x`, `multiple` or `multiplier`.
    Multiplier,
    Comma,
}

#[derive(Debug, Clone)]
struct Operand {
    value: f64,
    shape: OperandShape,
    currency: Option<String>,
}

impl Operand {
    fn is_share(&self) -> bool {
        self.shape != OperandShape::Plain
    }

    /// An answer in this operand's currency.
    fn amount(&self, value: f64) -> Option<Answer> {
        Some(value).filter(|v| v.is_finite()).map(|value| match &self.currency {
            Some(code) => Answer::Money { value, code: code.clone() },
            None => Answer::number(value, None),
        })
    }
}

type Rule = fn(&[Operand]) -> Option<Answer>;

struct Form {
    slots: Vec<Slot>,
    /// Words that must not be names of the user's own.
    keywords: Vec<&'static str>,
    rule: Rule,
}

/// A division that is undefined for zero or an overflow.
fn ratio(a: f64, b: f64) -> Option<f64> {
    Some(a / b).filter(|v| b != 0.0 && v.is_finite())
}

/// The ratio of two amounts in one currency.
fn percent_of(ops: &[Operand], top: f64, bottom: f64) -> Option<Answer> {
    let ratio = ratio(top, bottom).filter(|_| ops[0].currency == ops[1].currency)?;
    Some(Answer::of_kind(ratio, NumericKind::Percent))
}

fn times(ops: &[Operand], top: usize, bottom: usize) -> Option<Answer> {
    let plain = ops.iter().all(|o| o.currency.is_none() && !o.is_share());
    let ratio = ratio(ops[top].value, ops[bottom].value).filter(|_| plain)?;
    Some(Answer::of_kind(ratio, NumericKind::Multiplier))
}

/// Forms in order of precedence, spelled as they are typed: `_` is an
/// operand.
#[rustfmt::skip]
const FORMS: &[(&str, Rule)] = &[
    ("_ of _", |o| o[0].is_share().then(|| o[1].amount(o[0].value * o[1].value))?),
    ("_ on _", |o| o[0].is_share().then(|| o[1].amount(o[1].value * (1.0 + o[0].value)))?),
    ("_ off _", |o| o[0].is_share().then(|| o[1].amount(o[1].value * (1.0 - o[0].value)))?),
    ("_ is _ of what", |o| o[0].amount(ratio(o[0].value, o[1].value).filter(|_| o[1].is_share())?)),
    ("_ is _ off what", |o| o[0].amount(ratio(o[0].value, 1.0 - o[1].value).filter(|_| o[1].is_share())?)),
    ("_ is _ on what", |o| o[0].amount(ratio(o[0].value, 1.0 + o[1].value).filter(|_| o[1].is_share())?)),
    ("_ is what % of _", |o| percent_of(o, o[0].value, o[1].value)),
    ("_ is what % off _", |o| percent_of(o, o[1].value - o[0].value, o[1].value)),
    ("_ is what % on _", |o| percent_of(o, o[0].value - o[1].value, o[1].value)),
    ("_ as % of _", |o| percent_of(o, o[0].value, o[1].value)),
    ("_ as a % of _", |o| percent_of(o, o[0].value, o[1].value)),
    ("_ to _ is what %", |o| percent_of(o, o[1].value - o[0].value, o[0].value)),
    ("_ to _ as %", |o| percent_of(o, o[1].value - o[0].value, o[0].value)),
    ("_ to _ as a %", |o| percent_of(o, o[1].value - o[0].value, o[0].value)),
    ("_ as fraction", as_fraction),
    ("_ as a fraction", as_fraction),
    ("_ as %", as_percent),
    ("_ as a %", as_percent),
    ("_ as x of _", |o| times(o, 0, 1)),
    ("_ to _ as x", |o| times(o, 1, 0)),
    ("_ is _ , what is _", |o| {
        if !o[0].is_share() || o[1].currency != o[2].currency || o[1].value == 0.0 {
            return None;
        }
        let value = Some(o[2].value * o[0].value / o[1].value).filter(|v| v.is_finite())?;
        Some(Answer::of_kind(value, NumericKind::Percent))
    }),
    ("if _ is _ , what is _", |o| {
        let plain = o[0].currency.is_none() && o[2].currency.is_none() && o[0].value != 0.0;
        if !plain || o[1].shape != OperandShape::Percent {
            return None;
        }
        let value = Some(o[2].value * o[1].value / o[0].value).filter(|v| v.is_finite())?;
        Some(Answer::of_kind(value, NumericKind::Percent))
    }),
];

fn as_fraction(ops: &[Operand]) -> Option<Answer> {
    if ops[0].currency.is_some() || ops[0].shape == OperandShape::Multiplier {
        return None;
    }
    let fraction = Rational::from_f64(ops[0].value)?;
    Some(Answer::Number {
        value: fraction.value(),
        unit: None,
        kind: NumericKind::Fraction,
        fraction: Some(fraction),
    })
}

fn as_percent(ops: &[Operand]) -> Option<Answer> {
    let allowed = matches!(ops[0].shape, OperandShape::Plain | OperandShape::Fraction);
    (allowed && ops[0].currency.is_none()).then(|| Answer::of_kind(ops[0].value, NumericKind::Percent))
}

/// Forms whose words are free. Each spelling of `x` is a form of its own.
fn forms(names: &Names) -> impl Iterator<Item = Form> + '_ {
    let spellings = |text: &str| if text.contains(" x") { &["x", "multiple", "multiplier"][..] } else { &[""] };
    FORMS
        .iter()
        .flat_map(move |&(text, rule)| spellings(text).iter().map(move |spelling| (text, *spelling, rule)))
        .map(|(text, spelling, rule)| {
            let slots: Vec<Slot> = text
                .split(' ')
                .map(|word| match word {
                    "_" => Slot::Operand,
                    "%" => Slot::Percent,
                    "x" => Slot::Multiplier,
                    "," => Slot::Comma,
                    word => Slot::Word(word),
                })
                .collect();
            let words = slots.iter().filter_map(|slot| match slot {
                Slot::Word(word) => Some(*word),
                Slot::Multiplier => Some(spelling),
                _ => None,
            });
            Form { keywords: words.collect(), slots, rule }
        })
        .filter(|form| !form.keywords.iter().any(|word| names.contains(word)))
}

enum Fit {
    No,
    /// The line stops where an operand is due: `20% of`.
    Unfinished,
    Yes(Vec<Piece>),
}

fn fit(form: &Form, pieces: &[Piece], names: &Names) -> Fit {
    let mut operands = Vec::new();
    let mut rest = pieces;
    for slot in &form.slots {
        let Some(piece) = rest.first() else {
            return if matches!(slot, Slot::Operand) { Fit::Unfinished } else { Fit::No };
        };
        let mut used = 1;
        let fits = match slot {
            Slot::Word(word) => piece.is_word(word),
            Slot::Percent if piece.word.is_none() => trim(&piece.text) == "%",
            Slot::Percent => piece.is_word("percent") || piece.is_word("percentage"),
            Slot::Multiplier => ["x", "multiple", "multiplier"].iter().any(|w| piece.is_word(w)),
            Slot::Comma => piece.word.is_none() && trim(&piece.text) == ",",
            Slot::Operand => match operand(rest, names) {
                Some((operand, count)) => {
                    operands.push(operand);
                    used = count;
                    true
                }
                None => false,
            },
        };
        if !fits {
            return Fit::No;
        }
        rest = &rest[used..];
    }
    if rest.is_empty() { Fit::Yes(operands) } else { Fit::No }
}

/// The operand the pieces start with and how many of them it takes.
fn operand(pieces: &[Piece], names: &Names) -> Option<(Piece, usize)> {
    let first = &pieces[0];
    if let Some(word) = &first.word {
        if KEYWORDS.contains(&word.as_str()) && !names.contains(word) {
            return None;
        }
        if names.has_compound() {
            let goes_on = |p: &Piece| p.word.as_ref().is_some_and(|w| !KEYWORDS.contains(&w.as_str()));
            let words = 1 + pieces[1..].iter().take(5).take_while(|p| goes_on(p)).count();
            for count in 2..=words {
                let texts: Vec<&str> = pieces[..count].iter().map(|p| p.text.as_str()).collect();
                let name = texts.join(" ");
                if names.contains(&name) {
                    return Some((Piece { word: Some(name.to_lowercase()), text: name }, count));
                }
            }
        }
        return Some((first.clone(), 1));
    }
    let count = 1 + pieces[1..].iter().take_while(|p| p.extends_operand()).count();
    let texts: Vec<&str> = pieces[..count].iter().map(|p| p.text.as_str()).collect();
    Some((Piece::span(&texts.join(" ")), count))
}

fn read_operand(
    piece: &Piece,
    names: &Names,
    format: &NumberFormat,
    rates: &Rates,
) -> Result<Operand, &'static str> {
    const INVALID: &str = "Invalid expression";
    let operand = |value: f64, shape, currency| {
        if value.is_finite() { Ok(Operand { value, shape, currency }) } else { Err(INVALID) }
    };
    if let Some(entry) = piece.word.as_ref().and_then(|_| names.get(&piece.text)) {
        return match &entry.value {
            Value::Scalar { value, kind, .. } => {
                let shape = match kind {
                    NumericKind::Percent => OperandShape::Percent,
                    NumericKind::Multiplier => OperandShape::Multiplier,
                    NumericKind::Fraction => OperandShape::Fraction,
                    _ => OperandShape::Plain,
                };
                operand(*value, shape, None)
            }
            Value::Integer { value, .. } => operand(*value as f64, OperandShape::Plain, None),
            Value::Money { value, code } => operand(*value, OperandShape::Plain, Some(code.to_uppercase())),
            _ => Err(INVALID),
        };
    }
    match money::evaluate(&piece.text, names, format, rates) {
        Money::Amount { value, code } => operand(value, OperandShape::Plain, Some(code)),
        Money::Malformed => Err(INVALID),
        Money::RatesUnavailable => Err("Rates unavailable"),
        Money::None => {
            let (value, _, shape) =
                evaluate_operand(&piece.text, &names.variables(), format).map_err(|_| INVALID)?;
            operand(value, shape, None)
        }
    }
}

/// The division in `3 / 4 %`, which asks for the quotient as a percentage.
fn division_as_percent(line: &str) -> Option<&str> {
    let head = trim(line).strip_suffix('%')?.trim_end_matches('%').strip_suffix(' ')?;
    let head = trim(head);
    let mut depth = 0;
    let mut last = None;
    for c in head.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '+' | '-' | '*' | '/' | '×' | '÷' | '^' if depth == 0 => last = Some(c),
            c if c.is_alphabetic() => return None,
            _ => {}
        }
    }
    matches!(last, Some('/' | '÷')).then_some(head)
}

/// The detailed result of the phrase table alone. Token lines resolve
/// percent phrases with this entry: their operand failures are reported as
/// invalid references, while a dangling phrase keeps the generic message.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PercentForms {
    NotMine,
    Dangling,
    Malformed,
    RatesUnavailable,
    Answered(Answer),
}

pub(crate) fn evaluate_forms(
    line: &str,
    names: &Names,
    context: &Context,
    rates: &Rates,
    units: &UnitContext,
) -> PercentForms {
    let format = context.format;
    let pieces = pieces(line);
    if pieces.is_empty() || mixed::has_shape(line, names, &Context { units, ..*context }) {
        return PercentForms::NotMine;
    }
    let mut is_unfinished = false;
    for form in forms(names) {
        match fit(&form, &pieces, names) {
            Fit::No => {}
            Fit::Unfinished => is_unfinished = true,
            Fit::Yes(operands) => {
                let read = operands.iter().map(|p| read_operand(p, names, format, rates));
                let operands = match read.collect::<Result<Vec<_>, _>>() {
                    Ok(operands) => operands,
                    Err("Rates unavailable") => {
                        return PercentForms::RatesUnavailable;
                    }
                    Err(_) => return PercentForms::Malformed,
                };
                return match (form.rule)(&operands) {
                    Some(answer) => PercentForms::Answered(answer),
                    None => PercentForms::NotMine,
                };
            }
        }
    }
    if is_unfinished {
        PercentForms::Dangling
    } else {
        PercentForms::NotMine
    }
}

/// Whether the line reads as a percent phrase, finished or not.
pub fn has_shape(line: &str, names: &Names) -> bool {
    if division_as_percent(line).is_some() {
        return true;
    }
    let pieces = pieces(line);
    !pieces.is_empty() && forms(names).any(|form| !matches!(fit(&form, &pieces, names), Fit::No))
}

/// `None` when the line is no percent phrase.
pub fn evaluate(
    line: &str,
    names: &Names,
    context: &Context,
    rates: &Rates,
    units: &UnitContext,
) -> Option<Answer> {
    let format = context.format;
    if let Some(division) = division_as_percent(line) {
        let operand = read_operand(&Piece::span(division), names, format, rates);
        return Some(operand.map_or_else(Answer::error, |o| Answer::of_kind(o.value, NumericKind::Percent)));
    }
    match evaluate_forms(line, names, context, rates, units) {
        PercentForms::NotMine => None,
        PercentForms::Dangling | PercentForms::Malformed => Some(Answer::invalid()),
        PercentForms::RatesUnavailable => Some(Answer::error("Rates unavailable")),
        PercentForms::Answered(answer) => Some(answer),
    }
}
