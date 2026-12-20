//! Arithmetic in words: `square root of 16`, `half of 30 plus 4`,
//! `average of 2, 4 and 9`. A phrase is rewritten into the notation the
//! other lanes read and evaluated again.

use crate::answer::Answer;
use crate::budget;
use crate::currency::canonical_code;
use crate::functions::{self, is_grouping_comma, is_ident_char};
use crate::line::{self, Context};
use crate::logic::assignment;
use crate::names::Names;
use crate::region::NumberFormat;
use crate::text::{is_mark, is_number, trim};
use crate::units::resolve_expression;
use std::ops::Range;

pub struct Rewrite {
    /// Spellings to try in order: some operands only work as a function's
    /// arguments, others only as a written-out sum.
    pub candidates: Vec<String>,
    /// The words that were understood, for highlighting.
    pub keywords: Vec<Range<usize>>,
    /// Every word was understood, so a failure is an error and not prose.
    pub is_strict: bool,
}

/// `None` when the line has no phrase or is not made of phrases throughout.
pub fn rewrite(line: &str, names: &Names, format: &NumberFormat) -> Option<Rewrite> {
    let is_gate = |word: &str| GATE.contains(&word.to_ascii_lowercase().as_str());
    if !line.split(|c: char| !c.is_ascii_alphabetic()).any(is_gate) {
        return None;
    }
    let (head, body) = match assignment(line) {
        Some((left, right)) => (format!("{left}= "), right),
        None => (String::new(), line),
    };
    let offset = line.len() - body.len();
    let tokens = lex(body, names, format);
    let mut rewrite = Rewrite { candidates: vec![], keywords: vec![], is_strict: false };
    for form in [Form::Function, Form::Operators, Form::Swapped] {
        let mut parser = Parser::new(&tokens, format.argument_separator(), form);
        let candidate = head.clone() + &parser.line()?;
        if !budget::accepts(&candidate) {
            return None;
        }
        if rewrite.candidates.is_empty() {
            let keywords = parser.keywords.iter();
            rewrite.keywords = keywords.map(|r| r.start + offset..r.end + offset).collect();
            rewrite.is_strict = !parser.has_unknown_word;
        }
        rewrite.candidates.push(candidate);
        if !parser.depends_on_form {
            break;
        }
    }
    Some(rewrite)
}

pub fn evaluate(line: &str, names: &mut Names, context: &Context) -> Option<Answer> {
    let rewrite = rewrite(line, names, context.format)?;
    let mut failure = None;
    for (i, candidate) in rewrite.candidates.iter().enumerate() {
        let mut trial = names.clone();
        match line::evaluate(candidate, &mut trial, context) {
            None => continue,
            Some(error @ Answer::Error(_)) => {
                failure.get_or_insert(error);
            }
            // A difference has no sign: the swapped order follows.
            Some(answer) if i == 1 && rewrite.candidates.len() == 3 && is_negative(&answer) => continue,
            Some(answer) => {
                *names = trial;
                return Some(answer);
            }
        }
    }
    rewrite.is_strict.then(|| failure.unwrap_or_else(Answer::invalid))
}

fn is_negative(answer: &Answer) -> bool {
    matches!(answer,
        Answer::Number { value, .. } | Answer::Money { value, .. } | Answer::Variable { value, .. }
            if *value < 0.0)
}

#[rustfmt::skip]
const GATE: &[&str] = &[
    "root", "sqrt", "square", "cube", "squared", "cubed", "power", "half", "third", "thirds",
    "quarter", "quarters", "double", "triple", "twice", "absolute", "sine", "cosine", "tangent",
    "log", "logarithm", "average", "mean", "avg", "sum", "product", "median", "deviation", "max",
    "maximum", "largest", "biggest", "highest", "greatest", "min", "minimum", "smallest",
    "lowest", "least", "difference", "add", "subtract", "multiply", "divide", "round", "rounded",
    "plus", "minus", "times", "multiplied", "divided", "percent",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Function,
    Operators,
    Swapped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    /// A name of the user's own, taken whole.
    Name,
    Number,
    Space,
    Symbol,
}

struct Token<'a> {
    kind: Kind,
    text: &'a str,
    key: String,
    range: Range<usize>,
}

#[derive(Debug, Clone, Copy)]
enum Operation {
    /// Text before and after the operand.
    Wrap(&'static str, &'static str),
    List(&'static str),
    Difference,
    /// Words that join the two operands, and the answer with `{0}` and `{1}`.
    Pair(&'static [&'static str], &'static str),
}

/// Phrases and whether they need an `of`.
#[rustfmt::skip]
const PHRASES: &[(&[&str], bool, Operation)] = {
    use Operation::{Difference, List, Pair, Wrap};
    &[
        (&["square", "root"], false, Wrap("sqrt(", ")")),
        (&["sqrt"], false, Wrap("sqrt(", ")")),
        (&["cube", "root"], false, Wrap("(", ")^(1/3)")),
        (&["fourth", "root"], false, Wrap("(", ")^(1/4)")),
        (&["fifth", "root"], false, Wrap("(", ")^(1/5)")),
        (&["square"], true, Wrap("(", ")^2")),
        (&["cube"], true, Wrap("(", ")^3")),
        (&["half"], true, Wrap("((", ") / 2)")),
        (&["third"], true, Wrap("((", ") / 3)")),
        (&["quarter"], true, Wrap("((", ") / 4)")),
        (&["two", "thirds"], true, Wrap("((", ") × 2 / 3)")),
        (&["three", "quarters"], true, Wrap("((", ") × 3 / 4)")),
        (&["double"], false, Wrap("((", ") × 2)")),
        (&["twice"], false, Wrap("((", ") × 2)")),
        (&["triple"], false, Wrap("((", ") × 3)")),
        (&["absolute", "value"], true, Wrap("abs(", ")")),
        (&["sine"], true, Wrap("sin(", ")")),
        (&["cosine"], true, Wrap("cos(", ")")),
        (&["tangent"], true, Wrap("tan(", ")")),
        (&["natural", "logarithm"], true, Wrap("ln(", ")")),
        (&["natural", "log"], true, Wrap("ln(", ")")),
        (&["logarithm"], true, Wrap("log(", ")")),
        (&["log"], true, Wrap("log(", ")")),
        (&["average"], false, List("average")),
        (&["mean"], false, List("average")),
        (&["avg"], false, List("average")),
        (&["sum"], false, List("sum")),
        (&["product"], true, List("product")),
        (&["median"], true, List("median")),
        (&["standard", "deviation"], true, List("stdev")),
        (&["maximum"], false, List("max")),
        (&["max"], false, List("max")),
        (&["largest"], true, List("max")),
        (&["biggest"], true, List("max")),
        (&["highest"], true, List("max")),
        (&["greatest"], true, List("max")),
        (&["minimum"], false, List("min")),
        (&["min"], false, List("min")),
        (&["smallest"], true, List("min")),
        (&["lowest"], true, List("min")),
        (&["least"], true, List("min")),
        (&["difference", "between"], false, Difference),
        (&["add"], false, Pair(&["to"], "{1} + {0}")),
        (&["add"], false, Pair(&["and"], "{0} + {1}")),
        (&["subtract"], false, Pair(&["from"], "{1} - {0}")),
        (&["multiply"], false, Pair(&["by", "and"], "({0}) × ({1})")),
        (&["divide"], false, Pair(&["by"], "({0}) / ({1})")),
    ]
};

const ARTICLES: &[&str] = &["the", "a", "one"];

#[rustfmt::skip]
const CONNECTIVES: &[&str] = &[
    "of", "to", "in", "as", "per", "and", "or", "not", "if", "then", "else", "off", "on", "xor",
];

const KNOWN_WORDS: &[&str] = &["today", "now", "tomorrow", "yesterday", "true", "false"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Previous {
    Start,
    Operand,
    Unknown,
}

struct Parser<'a> {
    tokens: &'a [Token<'a>],
    separator: char,
    form: Form,
    at: usize,
    depth: usize,
    /// Steps left before the line is given up as prose.
    budget: usize,
    keywords: Vec<Range<usize>>,
    depends_on_form: bool,
    has_unknown_word: bool,
}

impl<'a> Parser<'a> {
    fn new(tokens: &'a [Token<'a>], separator: char, form: Form) -> Self {
        Parser {
            tokens,
            separator,
            form,
            at: 0,
            depth: 0,
            budget: 200 + 8 * tokens.len(),
            keywords: vec![],
            depends_on_form: false,
            has_unknown_word: false,
        }
    }

    fn peek(&self) -> Option<&'a Token<'a>> {
        self.tokens.get(self.at)
    }

    fn is_at(&self, text: &str) -> bool {
        self.peek().is_some_and(|t| t.text == text)
    }

    fn is_at_separator(&self) -> bool {
        self.peek().is_some_and(|t| t.text.chars().eq([self.separator]))
    }

    fn after_spaces(&self, mut at: usize) -> usize {
        while self.tokens.get(at).is_some_and(|t| t.kind == Kind::Space) {
            at += 1;
        }
        at
    }

    fn skip_spaces(&mut self) {
        self.at = self.after_spaces(self.at);
    }

    /// The position after `words` if they stand at `at`. With `unless_call`
    /// a function in front of a bracket is left alone.
    fn matches(&self, mut at: usize, words: &[&str], unless_call: bool) -> Option<usize> {
        for word in words {
            at = self.after_spaces(at);
            self.tokens.get(at).filter(|t| t.kind == Kind::Word && t.key == *word)?;
            at += 1;
        }
        let is_call = || {
            functions::is_known(words[0])
                && self.tokens.get(self.after_spaces(at)).is_some_and(|t| t.text == "(")
        };
        (!(unless_call && words.len() == 1 && is_call())).then_some(at)
    }

    fn take_words(&mut self, words: &[&str], unless_call: bool) -> bool {
        let Some(end) = self.matches(self.at, words, unless_call) else { return false };
        let taken = self.tokens[self.at..end].iter().filter(|t| t.kind == Kind::Word);
        self.keywords.extend(taken.map(|t| t.range.clone()));
        self.at = end;
        true
    }

    fn take(&mut self, words: &str) -> bool {
        self.take_words(&words.split(' ').collect::<Vec<_>>(), false)
    }

    fn mark(&self) -> (usize, usize) {
        (self.at, self.keywords.len())
    }

    fn back_to(&mut self, (at, keywords): (usize, usize)) {
        self.at = at;
        self.keywords.truncate(keywords);
    }

    fn line(&mut self) -> Option<String> {
        self.skip_spaces();
        let _ = self.take("what is") || self.take("what's") || self.take("calculate");
        let text = if self.take_words(&["round"], true) { self.round()? } else { self.expression(&[], false)? };
        self.skip_spaces();
        if self.is_at("?") {
            self.at += 1;
            self.skip_spaces();
        }
        (self.at == self.tokens.len() && !self.keywords.is_empty()).then_some(text)
    }

    fn round(&mut self) -> Option<String> {
        self.skip_spaces();
        if !self.is_at_operand() {
            return None;
        }
        let value = self.expression(&["to"], false)?;
        if !self.take("to") {
            return Some(format!("round({value})"));
        }
        let digits = self.precision()?;
        Some(format!("round({value}{} {digits})", self.separator))
    }

    /// `the nearest hundred`, `2 decimal places`.
    fn precision(&mut self) -> Option<i64> {
        self.take("the");
        self.take("nearest");
        let named = [
            ("whole number", 0), ("integer", 0), ("one", 0), ("ten", -1), ("hundred", -2),
            ("thousand", -3), ("million", -6),
        ];
        if let Some((_, digits)) = named.iter().find(|(words, _)| self.take(words)) {
            return Some(*digits);
        }
        self.skip_spaces();
        let mark = self.at;
        let digits = self.peek().filter(|t| t.kind == Kind::Number)?.text.parse().ok()?;
        self.at += 1;
        let units = ["decimal places", "decimal place", "decimals", "decimal", "places", "digits"];
        if units.iter().any(|unit| self.take(unit)) {
            return Some(digits);
        }
        self.at = mark;
        None
    }

    fn enter(&mut self) -> Option<()> {
        self.depth += 1;
        self.budget = self.budget.saturating_sub(1);
        (self.depth <= 32 && self.budget > 0).then_some(())
    }

    fn expression(&mut self, stops: &[&str], in_list: bool) -> Option<String> {
        let text = self.enter().and_then(|()| self.expression_body(stops, in_list));
        self.depth -= 1;
        text
    }

    fn expression_body(&mut self, stops: &[&str], in_list: bool) -> Option<String> {
        let mut out = String::new();
        let mut previous = Previous::Start;
        let mut is_numeric = false;
        while let Some(t) = self.peek() {
            self.budget = self.budget.saturating_sub(1);
            if self.budget == 0 {
                return None;
            }
            match t.kind {
                Kind::Space => {
                    out += t.text;
                    self.at += 1;
                    continue;
                }
                Kind::Number | Kind::Name => {
                    let root = if previous == Previous::Start { self.nth_root() } else { None };
                    match root {
                        Some(root) => out += &root,
                        None => {
                            out += t.text;
                            self.at += 1;
                        }
                    }
                    (previous, is_numeric) = (Previous::Operand, true);
                    continue;
                }
                Kind::Symbol => {
                    if matches!(t.text, ")" | "?") || (in_list && self.is_at_separator()) {
                        break;
                    }
                    if t.text == "(" {
                        out += &self.group()?;
                        (previous, is_numeric) = (Previous::Operand, true);
                        continue;
                    }
                    out += t.text;
                    self.at += 1;
                    if "+-−–*/×÷·^=<>!&|,;:".contains(t.text) {
                        (previous, is_numeric) = (Previous::Start, false);
                    }
                    continue;
                }
                Kind::Word => {}
            }
            if stops.contains(&t.key.as_str()) || (in_list && t.key == "and") {
                break;
            }
            if previous == Previous::Start {
                if let Some(phrase) = self.prefix_phrase() {
                    out += &phrase;
                    (previous, is_numeric) = (Previous::Operand, true);
                    continue;
                }
            } else {
                if let Some(symbol) = self.infix() {
                    out += symbol;
                    out.push(' ');
                    (previous, is_numeric) = (Previous::Start, false);
                    continue;
                }
                let is_percent = trim(&out).ends_with('%');
                if let Some(suffix) = is_numeric.then(|| self.suffix(is_percent)).flatten() {
                    out = trim(&out).to_owned() + suffix;
                    continue;
                }
                if previous == Previous::Operand {
                    if let Some(digits) = self.rounded() {
                        out = format!("round({}{} {digits})", trim(&out), self.separator);
                        continue;
                    }
                }
            }
            out += t.text;
            self.at += 1;
            is_numeric = false;
            previous = if CONNECTIVES.contains(&t.key.as_str()) {
                Previous::Start
            } else if functions::is_known(&t.key) || is_unit(t.text) {
                Previous::Operand
            } else {
                self.has_unknown_word |= !KNOWN_WORDS.contains(&t.key.as_str());
                Previous::Unknown
            };
        }
        Some(trim(&out).to_owned()).filter(|text| !text.is_empty())
    }

    fn suffix(&mut self, is_percent: bool) -> Option<&'static str> {
        if self.take("squared") {
            Some("^2")
        } else if self.take("cubed") {
            Some("^3")
        } else {
            (!is_percent && self.take("percent")).then_some("%")
        }
    }

    fn group(&mut self) -> Option<String> {
        self.at += 1;
        let inside = self.expression(&[], false)?;
        if !self.is_at(")") {
            return None;
        }
        self.at += 1;
        Some(format!("({inside})"))
    }

    fn infix(&mut self) -> Option<&'static str> {
        let mark = self.mark();
        let words = [
            ("plus", "+"), ("minus", "-"), ("times", "×"), ("multiplied by", "×"),
            ("divided by", "/"), ("to the power of", "^"),
        ];
        let (_, symbol) = words.iter().find(|(words, _)| self.take(words))?;
        self.skip_spaces();
        if self.is_at_operand() {
            return Some(symbol);
        }
        self.back_to(mark);
        None
    }

    fn rounded(&mut self) -> Option<i64> {
        let mark = self.mark();
        if !self.take("rounded") {
            return None;
        }
        if !self.take("to") {
            return Some(0);
        }
        let digits = self.precision();
        if digits.is_none() {
            self.back_to(mark);
        }
        digits
    }

    fn is_at_operand(&self) -> bool {
        self.peek().is_some_and(|t| match t.kind {
            Kind::Number | Kind::Name => true,
            Kind::Space => false,
            Kind::Symbol => "(-−+".contains(t.text) || is_currency_symbol(t.text),
            Kind::Word => functions::is_known(&t.key) || self.is_at_phrase(),
        })
    }

    fn is_at_phrase(&self) -> bool {
        let article = ARTICLES.iter().find_map(|article| self.matches(self.at, &[article], false));
        let at = self.after_spaces(article.unwrap_or(self.at));
        self.tokens.get(at).is_some_and(|t| t.kind == Kind::Number)
            || PHRASES.iter().any(|(words, needs_of, _)| {
                self.matches(at, words, true)
                    .is_some_and(|end| !needs_of || self.matches(end, &["of"], false).is_some())
            })
    }

    fn prefix_phrase(&mut self) -> Option<String> {
        let start = self.mark();
        let text = self.enter().and_then(|()| self.prefix_phrase_body());
        self.depth -= 1;
        if text.is_none() {
            self.back_to(start);
        }
        text
    }

    fn prefix_phrase_body(&mut self) -> Option<String> {
        let _ = ARTICLES.iter().any(|article| self.take(article));
        let mark = self.mark();
        if let Some(text) = self.log_base().or_else(|| self.nth_root()) {
            return Some(text);
        }
        for (words, needs_of, operation) in PHRASES {
            self.back_to(mark);
            if !self.take_words(words, true) {
                continue;
            }
            let has_of = self.take("of");
            if *needs_of && !has_of {
                continue;
            }
            if let Some(text) = self.spell(*operation, has_of) {
                return Some(text);
            }
        }
        None
    }

    fn spell(&mut self, operation: Operation, has_of: bool) -> Option<String> {
        let separator = format!("{} ", self.separator);
        match operation {
            Operation::Wrap(before, after) => Some(format!("{before}{}{after}", self.primary()?)),
            Operation::List(function) => {
                let items = self.list()?;
                if !has_of && items.len() < 2 {
                    return None;
                }
                let joined = |by: &str| items.iter().map(|i| format!("({i})")).collect::<Vec<_>>().join(by);
                let call = |items: &[&str]| format!("{function}({})", items.join(&separator));
                let items: Vec<&str> = items.iter().map(String::as_str).collect();
                if function == "product" {
                    return Some(format!("({})", joined(" × ")));
                }
                if function != "sum" && function != "average" {
                    return Some(call(&items));
                }
                let percents: Option<Vec<&str>> = items.iter().map(|i| percent_literal(i)).collect();
                if let Some(percents) = percents {
                    return Some(call(&percents) + "%");
                }
                self.depends_on_form = true;
                let total = format!("({})", joined(" + "));
                Some(match self.form {
                    Form::Function => call(&items),
                    _ if function == "sum" => total,
                    _ => format!("({total} / {})", items.len()),
                })
            }
            Operation::Difference => {
                let items = self.list()?;
                let [a, b] = &items[..] else { return None };
                self.depends_on_form = true;
                Some(match self.form {
                    Form::Function => format!("abs(({a}) - ({b}))"),
                    Form::Operators => format!("(({a}) - ({b}))"),
                    Form::Swapped => format!("(({b}) - ({a}))"),
                })
            }
            Operation::Pair(connectors, template) => {
                let first = self.expression(connectors, false)?;
                if !connectors.iter().any(|word| self.take(word)) {
                    return None;
                }
                self.skip_spaces();
                if !self.is_at_operand() {
                    return None;
                }
                let second = self.expression(&[], false)?;
                let (before, after) = template.split_at(template.find('}')? + 1);
                let fill = |part: &str| part.replace("{0}", &first).replace("{1}", &second);
                Some(fill(before) + &fill(after))
            }
        }
    }

    /// `3rd root of 27`.
    fn nth_root(&mut self) -> Option<String> {
        self.skip_spaces();
        let mark = self.mark();
        let ordinal = self.peek().filter(|t| t.kind == Kind::Number)?;
        let number = ["st", "nd", "rd", "th"].iter().find_map(|suffix| ordinal.key.strip_suffix(suffix))?;
        let n = number.parse::<i64>().ok().filter(|n| *n > 0)?;
        self.at += 1;
        self.keywords.push(ordinal.range.clone());
        if self.take("root") {
            self.take("of");
            if let Some(value) = self.primary() {
                return Some(format!("({value})^(1/{n})"));
            }
        }
        self.back_to(mark);
        None
    }

    fn log_base(&mut self) -> Option<String> {
        let mark = self.mark();
        let mut read = || {
            if !self.take("log base") && !self.take("logarithm base") {
                return None;
            }
            let base = self.primary()?;
            let value = self.take("of").then(|| self.primary())??;
            Some(format!("log({value}{} {base})", self.separator))
        };
        let text = read();
        if text.is_none() {
            self.back_to(mark);
        }
        text
    }

    fn list(&mut self) -> Option<Vec<String>> {
        let mut items = Vec::new();
        loop {
            self.skip_spaces();
            if !self.is_at_operand() {
                return None;
            }
            items.push(self.expression(&[], true)?);
            if self.is_at_separator() {
                self.at += 1;
                self.take("and");
            } else if !self.take("and") {
                return Some(items);
            }
        }
    }

    /// One operand: a number with its unit, a group, a call, a phrase.
    fn primary(&mut self) -> Option<String> {
        self.skip_spaces();
        if !self.is_at_operand() {
            return None;
        }
        let mut out = String::new();
        while let Some(t) = self.peek().filter(|t| t.kind == Kind::Symbol && t.text != "(") {
            if !"-−+".contains(t.text) && !is_currency_symbol(t.text) {
                return None;
            }
            out += t.text;
            self.at += 1;
        }
        let t = self.peek()?;
        match t.kind {
            Kind::Space => return None,
            Kind::Symbol => out += &self.group()?,
            Kind::Name => {
                out += t.text;
                self.at += 1;
            }
            Kind::Number => match self.nth_root() {
                Some(root) => out += &root,
                None => {
                    out += t.text;
                    self.at += 1;
                    self.unit(&mut out);
                }
            },
            Kind::Word => match self.prefix_phrase() {
                Some(phrase) => out += &phrase,
                None => {
                    if !functions::is_known(&t.key) {
                        return None;
                    }
                    self.at += 1;
                    self.skip_spaces();
                    if !self.is_at("(") {
                        return None;
                    }
                    out += t.text;
                    out += &self.group()?;
                }
            },
        }
        while self.peek().is_some() {
            if self.is_at("%") {
                out.push('%');
                self.at += 1;
            } else if self.is_at("^") {
                self.at += 1;
                out = format!("{out}^{}", self.primary()?);
            } else if let Some(suffix) = self.suffix(out.ends_with('%')) {
                out += suffix;
            } else {
                break;
            }
        }
        Some(out)
    }

    /// The unit or currency after a number: `16 m/s`, `16 €`.
    fn unit(&mut self, out: &mut String) {
        let at = |i: usize| self.tokens.get(i);
        let is_symbol = |i: usize| at(i).is_some_and(|t| is_currency_symbol(t.text));
        let is_unit_word = |i: usize| at(i).is_some_and(|t| t.kind == Kind::Word && is_unit(t.text));
        let has_gap = at(self.at).is_some_and(|t| t.kind == Kind::Space);
        let i = self.at + usize::from(has_gap && !is_symbol(self.at));
        let is_reserved = at(i).is_some_and(|t| {
            let key = t.key.as_str();
            CONNECTIVES.contains(&key) || ["plus", "minus", "times", "by", "from"].contains(&key)
        });
        let mut end = i + 1;
        if is_unit_word(i) && !is_reserved {
            while at(end).is_some_and(|t| t.text == "/") && is_unit_word(end + 1) {
                end += 2;
            }
        } else if !is_symbol(i) {
            return;
        }
        if has_gap {
            out.push(' ');
        }
        out.extend(self.tokens[i..end].iter().map(|t| t.text));
        self.at = end;
    }
}

fn is_unit(word: &str) -> bool {
    canonical_code(word).is_some() || resolve_expression(word).is_some()
}

fn is_currency_symbol(text: &str) -> bool {
    let is_sign = |c: char| {
        matches!(c, '$' | '¢'..='¥' | '֏' | '؋' | '߾' | '߿' | '৲' | '৳' | '৻' | '૱' | '௹' | '฿' | '៛'
            | '₠'..='₿' | '\u{20c0}' | '\u{a838}' | '\u{fdfc}' | '\u{fe69}' | '\u{ff04}'
            | '\u{ffe0}' | '\u{ffe1}' | '\u{ffe5}' | '\u{ffe6}')
    };
    let mut chars = text.chars();
    chars.next().is_some_and(is_sign) && chars.next().is_none()
}

/// The number of `12%`.
fn percent_literal(item: &str) -> Option<&str> {
    let number = trim(item.strip_suffix('%')?);
    let is_plain = number.chars().all(|c| is_number(c) || c == '.' || c == ',');
    (is_plain && !number.is_empty()).then_some(number)
}

fn lex<'a>(text: &'a str, names: &Names, format: &NumberFormat) -> Vec<Token<'a>> {
    let chars: Vec<char> = text.chars().collect();
    let mut offsets: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    offsets.push(text.len());
    let named = names.find(text);
    let has_space_groups = format.grouping_separator.is_whitespace()
        || format.input_grouping.iter().any(|c| c.is_whitespace());
    let digit = |k: usize| chars.get(k).is_some_and(char::is_ascii_digit);
    let three_digits = |k: usize| digit(k) && digit(k + 1) && digit(k + 2) && !digit(k + 3);
    let letter = |k: usize| chars.get(k).is_some_and(|c| c.is_alphabetic());
    let run = |from: usize, accepts: &dyn Fn(usize) -> bool| {
        (from..chars.len()).find(|&k| !accepts(k)).unwrap_or(chars.len())
    };

    let mut tokens = Vec::new();
    let mut k = 0;
    while k < chars.len() {
        let start = k;
        let c = chars[k];
        let name_end = named.iter().find(|m| m.range.start == offsets[k]).map(|m| m.range.end);
        let kind = if let Some(end) = name_end.and_then(|end| offsets.iter().position(|o| *o == end)) {
            k = end;
            Kind::Name
        } else if c.is_whitespace() {
            k = run(k, &|k| chars[k].is_whitespace());
            Kind::Space
        } else if digit(k) || (c == '.' && digit(k + 1)) {
            k = run(k + 1, &|k| match chars[k] {
                c if is_ident_char(c) => true,
                ',' if format.argument_separator() == ',' => is_grouping_comma(&chars, k),
                '.' | ',' | '\'' | '’' => digit(k + 1),
                c => c.is_whitespace() && has_space_groups && three_digits(k + 1) && is_number(chars[k - 1]),
            });
            Kind::Number
        } else if c.is_alphabetic() || c == '_' {
            k = run(k, &|k| {
                is_ident_char(chars[k]) || is_mark(chars[k]) || (matches!(chars[k], '\'' | '’') && letter(k + 1))
            });
            Kind::Word
        } else {
            k += 1;
            Kind::Symbol
        };
        let range = offsets[start]..offsets[k];
        let text = &text[range.clone()];
        tokens.push(Token { kind, text, key: text.to_lowercase().replace('’', "'"), range });
    }
    tokens
}
