//! The strict financial phrase lane: investments, loans, sales tax,
//! income tax and CPI inflation phrases.

use super::cpi_lane;
use super::income_tax_lane;
use super::tax_lane;
use crate::answer::Answer;
use crate::line::Context;
use crate::money::{self, Money};
use crate::names::{Names, Value};
use crate::number::NumericKind;
use crate::rates::Rates;
use crate::region::NumberFormat;
use crate::text::trim;
use unicode_segmentation::UnicodeSegmentation;

pub const MAX_LENGTH: usize = 160;
pub const MAX_YEARS: f64 = 1000.0;
pub const MAX_PERIODS: f64 = 400_000.0;
pub const MAX_RATE_PERCENT: f64 = 1000.0;

#[derive(Debug, Clone, PartialEq)]
pub enum MoneyResolution {
    Money { value: f64, code: String },
    RatesUnavailable,
    Malformed,
    None,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Result(Answer),
    Error(String),
    NotMine,
}

pub fn invalid() -> Outcome {
    Outcome::Error("Invalid financial expression".into())
}

pub fn rates_unavailable() -> Outcome {
    Outcome::Error("Rates unavailable".into())
}

pub type MoneyResolver<'a> = dyn Fn(&str, usize) -> MoneyResolution + 'a;

/// The shared money core behind a phrase operand, like Swift's
/// `FinancialPhraseLane.environmentResolver`.
pub fn environment_money(
    text: &str,
    names: &Names,
    format: &NumberFormat,
    rates: &Rates,
) -> MoneyResolution {
    let found = names.find(text);
    if let [only] = found.as_slice() {
        if only.range.start == 0 && only.range.end == text.len() {
            if let Value::Money { value, code } = &only.entry.value {
                if value.is_finite() {
                    return MoneyResolution::Money {
                        value: *value,
                        code: code.to_uppercase(),
                    };
                }
            }
        }
    }
    match money::evaluate(text, names, format, rates) {
        Money::Amount { value, code } => {
            MoneyResolution::Money { value, code: code.to_uppercase() }
        }
        Money::RatesUnavailable => MoneyResolution::RatesUnavailable,
        Money::Malformed => MoneyResolution::Malformed,
        Money::None => MoneyResolution::None,
    }
}

fn resolution_outcome(resolution: MoneyResolution, fallback: Outcome) -> Outcome {
    match resolution {
        MoneyResolution::RatesUnavailable => rates_unavailable(),
        MoneyResolution::Malformed => invalid(),
        MoneyResolution::None | MoneyResolution::Money { .. } => fallback,
    }
}

/// Evaluate a financial phrase against the context's financial settings.
/// `None` leaves the line to every other lane.
pub fn evaluate(line: &str, names: &Names, context: &Context) -> Option<Answer> {
    let trimmed = trim(line);
    if trimmed.is_empty() || trimmed.graphemes(true).count() > MAX_LENGTH {
        return None;
    }
    let resolve = |text: &str, _offset: usize| {
        environment_money(text, names, context.format, context.rates)
    };
    match dispatch(trimmed, names, context, &resolve) {
        Outcome::Result(answer) => Some(answer),
        Outcome::Error(message) => Some(Answer::Error(message.into())),
        Outcome::NotMine => None,
    }
}

/// The entry used by the linked-token route, whose resolver maps marker
/// operands by their exact UTF-16 position.
pub fn try_line(
    line: &str,
    names: &Names,
    context: &Context,
    resolver: Option<&MoneyResolver<'_>>,
) -> Outcome {
    let trimmed = trim(line);
    if trimmed.is_empty() || trimmed.graphemes(true).count() > MAX_LENGTH {
        return Outcome::NotMine;
    }
    match resolver {
        Some(resolve) => dispatch(trimmed, names, context, resolve),
        None => {
            let resolve = |text: &str, _offset: usize| {
                environment_money(text, names, context.format, context.rates)
            };
            dispatch(trimmed, names, context, &resolve)
        }
    }
}

fn dispatch(
    trimmed: &str,
    _names: &Names,
    context: &Context,
    resolve: &MoneyResolver<'_>,
) -> Outcome {
    let financial = context.financial();
    if let Some(outcome) = loan_shape(trimmed, resolve, context.format) {
        return outcome;
    }
    if let Some(outcome) =
        investment_shape(trimmed, resolve, context.format, context.rates)
    {
        return outcome;
    }
    if let Some(outcome) = tax_lane::try_line(trimmed, resolve, financial) {
        return outcome;
    }
    if let Some(outcome) =
        income_tax_lane::try_line(trimmed, resolve, context.rates, financial)
    {
        return outcome;
    }
    if let Some(outcome) = cpi_lane::try_line(trimmed, resolve, context.format, financial) {
        return outcome;
    }
    Outcome::NotMine
}

// MARK: - shared text helpers

pub(crate) fn starts_with_ci(text: &str, prefix: &str) -> bool {
    text.len() >= prefix.len()
        && text.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

/// The first byte range of `needle` (ASCII) in `haystack`, ignoring case.
pub(crate) fn find_ci(haystack: &str, needle: &str) -> Option<std::ops::Range<usize>> {
    if needle.is_empty() {
        return Some(0..0);
    }
    let haystack = haystack.as_bytes();
    let needle = needle.as_bytes();
    if haystack.len() < needle.len() {
        return None;
    }
    (0..=haystack.len() - needle.len())
        .find(|&start| haystack[start..start + needle.len()].eq_ignore_ascii_case(needle))
        .map(|start| start..start + needle.len())
}

/// The last byte range of `needle` (ASCII) in `haystack`, ignoring case.
pub(crate) fn rfind_ci(haystack: &str, needle: &str) -> Option<std::ops::Range<usize>> {
    if needle.is_empty() {
        let end = haystack.len();
        return Some(end..end);
    }
    let haystack = haystack.as_bytes();
    let needle = needle.as_bytes();
    if haystack.len() < needle.len() {
        return None;
    }
    (0..=haystack.len() - needle.len())
        .rev()
        .find(|&start| haystack[start..start + needle.len()].eq_ignore_ascii_case(needle))
        .map(|start| start..start + needle.len())
}

pub(crate) fn drop_prefix_chars(text: &str, count: usize) -> &str {
    text.char_indices().nth(count).map_or("", |(at, _)| &text[at..])
}

pub(crate) fn drop_suffix_chars(text: &str, count: usize) -> &str {
    if count == 0 {
        return text;
    }
    let total = text.chars().count();
    if count >= total {
        return "";
    }
    let keep = total - count;
    text.char_indices().nth(keep).map_or(text, |(at, _)| &text[..at])
}

pub(crate) fn leading_spaces_tabs(text: &str) -> usize {
    text.chars().take_while(|c| *c == ' ' || *c == '\t').count()
}

pub(crate) fn char_count(text: &str) -> usize {
    text.chars().count()
}

// MARK: - number grammar

/// A strict decimal literal honoring the active regional separators
/// (grouping stripped; a decimal comma is accepted in comma modes).
pub(crate) fn parse_number(raw: &str, format: &NumberFormat) -> Option<f64> {
    let trimmed = trim(raw);
    if trimmed.is_empty() || trimmed.chars().count() > 40 {
        return None;
    }
    let mut text = trimmed.to_owned();
    if format.decimal_comma() {
        text = text.replace(format.grouping_separator, "");
        text = text.replace(',', ".");
    } else {
        text = text.replace(',', "");
        if !format.legacy {
            for glyph in
                std::iter::once(format.grouping_separator).chain(format.input_grouping.iter().copied())
            {
                text = text.replace(glyph, "");
            }
        }
    }
    parse_decimal_text(&text)
}

fn parse_decimal_text(text: &str) -> Option<f64> {
    let bytes = text.as_bytes();
    let mut i = 0;
    if bytes.get(i).is_some_and(|b| *b == b'+' || *b == b'-') {
        i += 1;
    }
    let mut digits = 0;
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
        digits += 1;
    }
    if bytes.get(i) == Some(&b'.') {
        i += 1;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    if bytes.get(i).is_some_and(|b| *b == b'e' || *b == b'E') {
        i += 1;
        if bytes.get(i).is_some_and(|b| *b == b'+' || *b == b'-') {
            i += 1;
        }
        let start = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == start {
            return None;
        }
    }
    if i != bytes.len() {
        return None;
    }
    let value: f64 = text.parse().ok()?;
    value.is_finite().then_some(value)
}

/// `R%` -> the fraction (`7` -> `0.07`).
pub(crate) fn parse_percent(text: &str, format: &NumberFormat) -> Option<f64> {
    let body = trim(text);
    let body = body.strip_suffix('%')?;
    let percent = parse_number(body, format)?;
    if percent.is_finite() && percent.abs() <= MAX_RATE_PERCENT {
        Some(percent / 100.0)
    } else {
        None
    }
}

/// `<N> years` (the loan/CAGR tail).
pub(crate) fn parse_year_count(text: &str, format: &NumberFormat) -> Option<f64> {
    let mut body = trim(text).to_lowercase();
    for suffix in [" years", " year"] {
        if body.ends_with(suffix) {
            body.truncate(body.len() - suffix.len());
            body = trim(&body).to_owned();
            break;
        }
    }
    let years = parse_number(&body, format)?;
    (years.is_finite() && years > 0.0 && years <= MAX_YEARS).then_some(years)
}

/// `at|@ R%` (the rate tail after `years`).
fn parse_rate_tail(text: &str, format: &NumberFormat) -> Option<f64> {
    let tokens: Vec<&str> = trim(text)
        .split(|c| c == ' ' || c == '\t')
        .filter(|token| !token.is_empty())
        .collect();
    if tokens.len() != 2 || !(tokens[0].eq_ignore_ascii_case("at") || tokens[0] == "@") {
        return None;
    }
    parse_percent(tokens[1], format)
}

// MARK: - loan shapes

#[derive(Clone, Copy)]
enum LoanFrequency {
    Daily,
    Monthly,
    Annual,
}

impl LoanFrequency {
    fn periods_per_year(self) -> f64 {
        match self {
            LoanFrequency::Daily => 365.0,
            LoanFrequency::Monthly => 12.0,
            LoanFrequency::Annual => 1.0,
        }
    }
}

#[derive(Clone, Copy)]
enum LoanRequest {
    Repayment(LoanFrequency),
    Interest(LoanFrequency),
    TotalRepayment,
    TotalInterest,
}

#[rustfmt::skip]
const LOAN_HEADS: &[(&str, LoanRequest)] = &[
    ("daily repayment on ", LoanRequest::Repayment(LoanFrequency::Daily)),
    ("monthly repayment on ", LoanRequest::Repayment(LoanFrequency::Monthly)),
    ("annual repayment on ", LoanRequest::Repayment(LoanFrequency::Annual)),
    ("daily interest on ", LoanRequest::Interest(LoanFrequency::Daily)),
    ("monthly interest on ", LoanRequest::Interest(LoanFrequency::Monthly)),
    ("annual interest on ", LoanRequest::Interest(LoanFrequency::Annual)),
    ("total repayment on ", LoanRequest::TotalRepayment),
    ("total interest on ", LoanRequest::TotalInterest),
];

#[derive(Debug, Clone, Copy)]
pub(crate) struct LoanTerms {
    pub years: f64,
    /// The entered annual rate as a FRACTION (`0.06` for 6%).
    pub annual_rate: f64,
}

#[derive(Debug, Clone, Copy)]
struct LoanSchedule {
    total: f64,
    total_interest: f64,
}

fn loan_shape(
    line: &str,
    resolve: &MoneyResolver<'_>,
    format: &NumberFormat,
) -> Option<Outcome> {
    for &(head, request) in LOAN_HEADS {
        if !starts_with_ci(line, head) {
            continue;
        }
        let body = &line[head.len()..];
        let Some(split) = split_over_tail(body) else {
            return Some(invalid());
        };
        let principal_resolution =
            resolve(split.operand, char_count(head) + split.offset);
        let MoneyResolution::Money { value: principal, code } = principal_resolution else {
            if principal_resolution == MoneyResolution::RatesUnavailable {
                return Some(rates_unavailable());
            }
            return Some(invalid());
        };
        let Some(terms) = parse_loan_terms(split.tail, format) else {
            return Some(invalid());
        };
        let Some(schedule) = amortization(principal, terms) else {
            return Some(invalid());
        };
        let value = match request {
            LoanRequest::Repayment(frequency) => {
                schedule.total / (frequency.periods_per_year() * terms.years)
            }
            LoanRequest::Interest(frequency) => {
                schedule.total_interest / (frequency.periods_per_year() * terms.years)
            }
            LoanRequest::TotalRepayment => schedule.total,
            LoanRequest::TotalInterest => schedule.total_interest,
        };
        if !value.is_finite() {
            return Some(invalid());
        }
        return Some(Outcome::Result(Answer::Money { value, code }));
    }
    None
}

fn split_over_tail(body: &str) -> Option<TailSplit<'_>> {
    let range = find_ci(body, " over ")?;
    let raw_operand = &body[..range.start];
    let operand = trim(raw_operand);
    let tail = &body[range.end..];
    if operand.is_empty() {
        return None;
    }
    Some(TailSplit { operand, offset: leading_spaces_tabs(raw_operand), tail })
}

fn parse_loan_terms(tail: &str, format: &NumberFormat) -> Option<LoanTerms> {
    let body = trim(tail);
    let split_range = find_ci(body, " years ")
        .or_else(|| find_ci(body, " year "))?;
    let years_text = &body[..split_range.start];
    let rest = &body[split_range.end..];
    let years = parse_year_count(&format!("{years_text} years"), format)?;
    let rate = parse_rate_tail(rest, format)?;
    Some(LoanTerms { years, annual_rate: rate })
}

/// ONE monthly amortization schedule for every requested frequency:
/// `rm = annualRate/12`, `nm = 12*years`,
/// `pmt = P*rm/(1-(1+rm)^-nm)` (zero rate: `P/nm`), `total = pmt*nm`.
fn amortization(principal: f64, terms: LoanTerms) -> Option<LoanSchedule> {
    if !principal.is_finite()
        || !(terms.years > 0.0 && terms.years <= MAX_YEARS)
        || !terms.annual_rate.is_finite()
        || !(terms.annual_rate < 1.0)
    {
        return None;
    }
    let nm = 12.0 * terms.years;
    if !nm.is_finite() || !(nm > 0.0) || nm > MAX_PERIODS * 12.0 {
        return None;
    }
    let rm = terms.annual_rate / 12.0;
    let payment = if rm == 0.0 {
        principal / nm
    } else {
        let base = (1.0 + rm).powf(-nm);
        if !base.is_finite() || 1.0 - base == 0.0 {
            return None;
        }
        principal * rm / (1.0 - base)
    };
    let total = payment * nm;
    if !payment.is_finite() || !total.is_finite() {
        return None;
    }
    Some(LoanSchedule { total, total_interest: total - principal })
}

// MARK: - investment shapes

struct TailSplit<'a> {
    operand: &'a str,
    offset: usize,
    tail: &'a str,
}

/// Split `<money> after|for <tail>` at the first matching tail keyword
/// whose sides are nonempty.
fn split_at_tail(body: &str) -> Option<TailSplit<'_>> {
    for keyword in [" after ", " for "] {
        let Some(range) = find_ci(body, keyword) else { continue };
        let raw_operand = &body[..range.start];
        let operand = trim(raw_operand);
        let tail = &body[range.end..];
        if operand.is_empty() || trim(tail).is_empty() {
            continue;
        }
        return Some(TailSplit {
            operand,
            offset: leading_spaces_tabs(raw_operand),
            tail,
        });
    }
    None
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct YearsTail {
    pub years: f64,
    /// The annual rate as a FRACTION.
    pub annual_rate: f64,
    pub periods_per_year: f64,
}

fn investment_shape(
    line: &str,
    resolve: &MoneyResolver<'_>,
    format: &NumberFormat,
    rates: &Rates,
) -> Option<Outcome> {
    for (prefix, kind) in
        [("interest on ", InvestmentKind::Interest), ("present value of ", InvestmentKind::PresentValue)]
    {
        if !starts_with_ci(line, prefix) {
            continue;
        }
        let body = &line[prefix.len()..];
        let Some(split) = split_at_tail(body) else {
            return Some(invalid());
        };
        let resolution =
            resolve(split.operand, char_count(prefix) + split.offset);
        let MoneyResolution::Money { value, code } = resolution else {
            return Some(resolution_outcome(resolution, Outcome::NotMine));
        };
        let Some(tail) = parse_years_tail(split.tail, format) else {
            return Some(invalid());
        };
        return Some(match kind {
            InvestmentKind::Interest => match compute_future_value(value, tail) {
                Some(result) => Outcome::Result(Answer::Money { value: result - value, code }),
                None => invalid(),
            },
            InvestmentKind::PresentValue => match compute_present_value(value, tail) {
                Some(present) => Outcome::Result(Answer::Money { value: present, code }),
                None => invalid(),
            },
        });
    }

    if starts_with_ci(line, "annual return on ") {
        let head = "annual return on ";
        let body = &line[head.len()..];
        return Some(cagr_shape(body, char_count(head), resolve, format, rates));
    }

    if let Some(roi) = roi_shape(line, resolve, rates) {
        return Some(roi);
    }

    if let Some(split) = split_at_tail(line) {
        match resolve(split.operand, split.offset) {
            MoneyResolution::Money { value, code } => {
                let Some(tail) = parse_years_tail(split.tail, format) else {
                    return Some(invalid());
                };
                let Some(result) = compute_future_value(value, tail) else {
                    return Some(invalid());
                };
                return Some(Outcome::Result(Answer::Money { value: result, code }));
            }
            MoneyResolution::RatesUnavailable => return Some(rates_unavailable()),
            MoneyResolution::Malformed => return Some(invalid()),
            MoneyResolution::None => return None,
        }
    }
    None
}

enum InvestmentKind {
    Interest,
    PresentValue,
}

/// `<money> invested <money2> returned` -> ROI multiplier.
fn roi_shape(
    line: &str,
    resolve: &MoneyResolver<'_>,
    rates: &Rates,
) -> Option<Outcome> {
    let invested = find_ci(line, " invested ")?;
    let returned = find_ci(line, " returned")?;
    if invested.end > returned.start {
        return None;
    }
    let raw_left = &line[..invested.start];
    let raw_right = &line[invested.end..returned.start];
    let left = trim(raw_left);
    let right = trim(raw_right);
    if left.is_empty() || right.is_empty() {
        return None;
    }
    let left_offset = leading_spaces_tabs(raw_left);
    let right_offset = char_count(&line[..invested.end]) + leading_spaces_tabs(raw_right);
    let tail = trim(&line[returned.end..]);
    if !tail.is_empty() {
        return None;
    }
    let invested_resolution = resolve(left, left_offset);
    let returned_resolution = resolve(right, right_offset);
    let (MoneyResolution::Money { value: p, code }, MoneyResolution::Money { value: f, code: f_code }) =
        (invested_resolution.clone(), returned_resolution.clone())
    else {
        for resolution in [invested_resolution, returned_resolution] {
            if resolution == MoneyResolution::RatesUnavailable {
                return Some(rates_unavailable());
            }
        }
        return None;
    };
    if !(p > 0.0) {
        return Some(invalid());
    }
    let returned_in_invested = if code == f_code {
        f
    } else {
        match rates.rate(&f_code, &code) {
            Some(rate) if rate.is_finite() && rate > 0.0 => f * rate,
            _ => return Some(rates_unavailable()),
        }
    };
    if !returned_in_invested.is_finite() {
        return Some(invalid());
    }
    let roi = (returned_in_invested - p) / p;
    if !roi.is_finite() {
        return Some(invalid());
    }
    Some(Outcome::Result(Answer::Number {
        value: roi,
        unit: None,
        kind: NumericKind::Multiplier,
        fraction: None,
    }))
}

/// `annual return on <money> invested <money2> returned after N years`.
fn cagr_shape(
    body: &str,
    offset_base: usize,
    resolve: &MoneyResolver<'_>,
    format: &NumberFormat,
    rates: &Rates,
) -> Outcome {
    let Some(invested) = find_ci(body, " invested ") else {
        return invalid();
    };
    let Some(returned) = find_ci(body, " returned") else {
        return invalid();
    };
    if invested.end > returned.start {
        return invalid();
    }
    let raw_left = &body[..invested.start];
    let raw_right = &body[invested.end..returned.start];
    let left = trim(raw_left);
    let right = trim(raw_right);
    let tail = trim(&body[returned.end..]);
    let left_offset = offset_base + leading_spaces_tabs(raw_left);
    let right_offset =
        offset_base + char_count(&body[..invested.end]) + leading_spaces_tabs(raw_right);
    let left_resolution = resolve(left, left_offset);
    let right_resolution = resolve(right, right_offset);
    let (MoneyResolution::Money { value: p, code }, MoneyResolution::Money { value: f, code: f_code }) =
        (left_resolution.clone(), right_resolution.clone())
    else {
        if left_resolution == MoneyResolution::RatesUnavailable
            || right_resolution == MoneyResolution::RatesUnavailable
        {
            return rates_unavailable();
        }
        return invalid();
    };
    if !(p > 0.0 && f > 0.0) {
        return invalid();
    }
    let returned_in_invested = if code == f_code {
        f
    } else {
        match rates.rate(&f_code, &code) {
            Some(rate) if rate.is_finite() && rate > 0.0 => f * rate,
            _ => return rates_unavailable(),
        }
    };
    if !returned_in_invested.is_finite() || !(returned_in_invested > 0.0) {
        return invalid();
    }
    if !starts_with_ci(tail, "after ") {
        return invalid();
    }
    let years_text = &tail["after ".len()..];
    let Some(years) = parse_year_count(years_text, format) else {
        return invalid();
    };
    let ratio = returned_in_invested / p;
    let cagr = ratio.powf(1.0 / years) - 1.0;
    if !cagr.is_finite() || !(ratio > 0.0) {
        return invalid();
    }
    Outcome::Result(Answer::Number {
        value: cagr,
        unit: None,
        kind: NumericKind::Percent,
        fraction: None,
    })
}

fn compute_future_value(principal: f64, tail: YearsTail) -> Option<f64> {
    let factor = compound_factor(tail)?;
    let value = principal * factor;
    value.is_finite().then_some(value)
}

/// The compound factor `(1+R/m)^(m*y)` with the full domain/bound checks.
fn compound_factor(tail: YearsTail) -> Option<f64> {
    if !(tail.years > 0.0 && tail.years <= MAX_YEARS)
        || !tail.annual_rate.is_finite()
        || tail.annual_rate.abs() > MAX_RATE_PERCENT / 100.0
        || !(tail.periods_per_year > 0.0 && tail.periods_per_year <= 366.0)
    {
        return None;
    }
    let m = tail.periods_per_year;
    if tail.years * m > MAX_PERIODS {
        return None;
    }
    let base = 1.0 + tail.annual_rate / m;
    let exponent = m * tail.years;
    if !base.is_finite() || !exponent.is_finite() {
        return None;
    }
    if base == 0.0 {
        if exponent > 0.0 {
            return Some(0.0);
        }
        return None;
    }
    if base < 0.0 && exponent != exponent.round() {
        return None;
    }
    let factor = base.powf(exponent);
    (factor.is_finite() && factor >= 0.0).then_some(factor)
}

/// `PV = FV / (1+R/m)^(m*y)` (the exact inverse; a zero factor is
/// rejected).
fn compute_present_value(future_value: f64, tail: YearsTail) -> Option<f64> {
    let factor = compound_factor(tail)?;
    if !(factor > 0.0) {
        return None;
    }
    let value = future_value / factor;
    value.is_finite().then_some(value)
}

/// `<N> years at|@ <R>% [compounding <freq>]`.
fn parse_years_tail(text: &str, format: &NumberFormat) -> Option<YearsTail> {
    let tokens: Vec<&str> = trim(text)
        .split(|c| c == ' ' || c == '\t')
        .filter(|token| !token.is_empty())
        .collect();
    if tokens.len() < 4 {
        return None;
    }
    if !(tokens[1].eq_ignore_ascii_case("years") || tokens[1].eq_ignore_ascii_case("year")) {
        return None;
    }
    let years = parse_year_count(tokens[0], format)?;
    let mut index = 2;
    let connector = tokens[index].to_lowercase();
    if !(connector == "at" || connector == "@") {
        return None;
    }
    index += 1;
    if index >= tokens.len() {
        return None;
    }
    let rate = parse_percent(tokens[index], format)?;
    index += 1;
    let mut periods = 1.0;
    if index < tokens.len() {
        let word = tokens[index].to_lowercase();
        if !(word == "compounding" || word == "compounded") {
            return None;
        }
        index += 1;
        if index >= tokens.len() {
            return None;
        }
        periods = match tokens[index].to_lowercase().as_str() {
            "annually" | "annual" => 1.0,
            "quarterly" | "quarter" => 4.0,
            "monthly" | "month" => 12.0,
            "daily" | "day" => 365.0,
            _ => return None,
        };
        index += 1;
    }
    if index != tokens.len() {
        return None;
    }
    Some(YearsTail { years, annual_rate: rate, periods_per_year: periods })
}
