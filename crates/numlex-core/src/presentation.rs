//! How answers look: their notation and where signs and currencies go. Only
//! texts depend on it, never values.

use crate::answer::Answer;
use crate::currency;
use crate::display;
use crate::duration;
use crate::format::{display_value, group, mantissa, SCIENTIFIC_THRESHOLD};
use crate::number::NumericKind;
use crate::pattern::Pattern;
use crate::region::NumberFormat;
use crate::sheet::LineResult;
use crate::units::{resolve_expression, UnitKind};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Presentation {
    pub notation: Notation,
    pub negative: Negative,
    pub currency: CurrencyPlace,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Notation {
    #[default]
    Automatic,
    /// Never `100k`.
    Decimal,
    Scientific,
    Engineering,
    Fraction { max_denominator: u32 },
    /// Times as `1 hour 30 minutes`.
    Timespan,
    Custom(Box<Pattern>),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Negative {
    #[default]
    Minus,
    Parentheses,
    TrailingMinus,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CurrencyPlace {
    #[default]
    Before,
    BeforeSpaced,
    After,
    AfterSpaced,
}

impl Presentation {
    /// What the answer column shows.
    pub fn row(&self, result: &LineResult, places: usize, format: &NumberFormat) -> Option<String> {
        self.answer(result, places, format, true)
    }

    /// The same without shortening, for the clipboard.
    pub fn full(&self, result: &LineResult, places: usize, format: &NumberFormat) -> Option<String> {
        self.answer(result, places, format, false)
    }

    fn answer(&self, result: &LineResult, places: usize, format: &NumberFormat, is_row: bool) -> Option<String> {
        let plain = || if is_row { display::row(result, places, format) } else { display::full(result, places, format) };
        if *self == Presentation::default() {
            return plain();
        }
        let LineResult::Answer(answer) = result else { return plain() };
        let unshortened = format.without_compact_notation();
        Some(match answer {
            Answer::Money { value, code } => self.money(*value, code, format),
            Answer::Number { value, unit: Some(code), .. } if display::is_currency_code(code) => {
                self.money(*value, code, format)
            }
            Answer::Number { value, unit: Some(unit), kind: NumericKind::Plain | NumericKind::Duration, .. }
                if self.notation == Notation::Timespan && is_time(unit) =>
            {
                self.signed(&timespan(*value, unit, places, format)?)
            }
            Answer::Number { kind: NumericKind::Duration | NumericKind::Timespan | NumericKind::TimecodeSeconds, .. }
            | Answer::Number { fraction: Some(_), .. }
            | Answer::Variable { fraction: Some(_), .. } => self.signed(&plain()?),
            Answer::Number { value, unit, kind, .. } => {
                let is_short = is_row && *kind == NumericKind::Plain;
                let number = self.kinded(*value, *kind, places, if is_short { format } else { &unshortened });
                match unit {
                    Some(unit) => format!("{number} {}", display::unit_text(unit, *value)),
                    None => number,
                }
            }
            Answer::Variable { value, kind, .. } => self.kinded(*value, *kind, places, &unshortened),
            Answer::Integer { value, radix } | Answer::IntegerVariable { value, radix, .. }
                if *radix == 10 || *value < 0 =>
            {
                self.integer(*value, places, format)
            }
            _ => return plain(),
        })
    }

    fn kinded(&self, value: f64, kind: NumericKind, places: usize, format: &NumberFormat) -> String {
        match kind {
            NumericKind::Percent => self.signed(&(self.unsigned(value * 100.0, places, format) + "%")),
            NumericKind::Multiplier => self.signed(&(self.unsigned(value, places, format) + "x")),
            _ => self.number(value, places, format),
        }
    }

    fn integer(&self, value: i64, places: usize, format: &NumberFormat) -> String {
        let is_exact = value.unsigned_abs() <= 1 << f64::MANTISSA_DIGITS;
        match self.notation {
            Notation::Scientific | Notation::Engineering => self.number(value as f64, places, format),
            Notation::Custom(_) if is_exact => self.number(value as f64, places, format),
            _ => self.signed(&display::integer(value, 10, format)),
        }
    }

    /// A bare number, such as the total of a sheet.
    pub fn number(&self, value: f64, places: usize, format: &NumberFormat) -> String {
        let text = self.unsigned(value, places, format);
        // A value that rounds to zero has no sign.
        let is_zero = value != 0.0 && value.is_finite() && !text.contains(|c| matches!(c, '1'..='9'));
        self.signed(if is_zero { text.trim_start_matches('-') } else { &text })
    }

    /// The number with a plain minus in front.
    fn unsigned(&self, value: f64, places: usize, format: &NumberFormat) -> String {
        let automatic = |format| display_value(value, places, format);
        if !value.is_finite() {
            return automatic(format);
        }
        let plain = format.without_compact_notation();
        match &self.notation {
            Notation::Automatic | Notation::Timespan => automatic(format),
            Notation::Decimal => automatic(&plain),
            Notation::Scientific => exponential(value, places, false, format),
            Notation::Engineering => exponential(value, places, true, format),
            Notation::Fraction { max_denominator } => {
                fraction(value, *max_denominator).unwrap_or_else(|| automatic(&plain))
            }
            // Past that, most digits would be made up.
            Notation::Custom(_) if value.abs() >= SCIENTIFIC_THRESHOLD => automatic(format),
            Notation::Custom(pattern) => {
                let (text, is_negative) = pattern.render(value, "", format);
                if is_negative { format!("-{text}") } else { text }
            }
        }
    }

    /// Amounts keep their cents in every notation but a pattern.
    pub fn money(&self, value: f64, code: &str, format: &NumberFormat) -> String {
        let symbol = currency::symbol(code).map_or_else(|| code.to_uppercase(), str::to_owned);
        if let Notation::Custom(pattern) = &self.notation {
            if value.abs() < SCIENTIFIC_THRESHOLD {
                let (text, is_negative) = pattern.render(value, &symbol, format);
                let text = if pattern.has_currency() { text } else { self.placed(&text, code) };
                return self.signed(&if is_negative { format!("-{text}") } else { text });
            }
        }
        let body = display::money_body(value.abs(), code, format);
        let sign = if value < 0.0 { "-" } else { "" };
        self.signed(&format!("{sign}{}", self.placed(&body, code)))
    }

    fn placed(&self, amount: &str, code: &str) -> String {
        match (currency::symbol(code), self.currency) {
            (None, _) => format!("{amount} {}", code.to_uppercase()),
            (Some(symbol), CurrencyPlace::Before) => format!("{symbol}{amount}"),
            (Some(symbol), CurrencyPlace::BeforeSpaced) => format!("{symbol} {amount}"),
            (Some(symbol), CurrencyPlace::After) => format!("{amount}{symbol}"),
            (Some(symbol), CurrencyPlace::AfterSpaced) => format!("{amount} {symbol}"),
        }
    }

    /// Moves a minus to where the user wants it.
    fn signed(&self, text: &str) -> String {
        match (text.strip_prefix('-'), self.negative) {
            (None, _) | (_, Negative::Minus) => text.to_owned(),
            (Some(text), Negative::Parentheses) => format!("({text})"),
            (Some(text), Negative::TrailingMinus) => format!("{text}-"),
        }
    }
}

fn exponential(value: f64, places: usize, is_engineering: bool, format: &NumberFormat) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let whole = |exponent: i32| if is_engineering { exponent.rem_euclid(3) as usize + 1 } else { 1 };
    let (text, exponent) = mantissa(value.abs(), places.min(10), whole);
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    let sign = if value < 0.0 { "-" } else { "" };
    format!("{sign}{}e{exponent:+}", text.replace('.', &format.decimal_separator.to_string()))
}

/// `1 1/2`: the nearest fraction, if it is close enough to stand for the value.
fn fraction(value: f64, max_denominator: u32) -> Option<String> {
    let magnitude = value.abs();
    let mut rest = magnitude;
    let (mut before, mut last) = ((0.0, 1.0), (1.0, 0.0));
    loop {
        let whole = rest.floor();
        let next: (f64, f64) = (whole * last.0 + before.0, whole * last.1 + before.1);
        if next.1 > f64::from(max_denominator) {
            break;
        }
        (before, last) = (last, next);
        if rest - whole < 1e-12 {
            break;
        }
        rest = 1.0 / (rest - whole);
    }
    let (numerator, denominator) = last;
    let is_close = (magnitude - numerator / denominator).abs() <= 1e-4 * magnitude.max(1.0);
    if !is_close || numerator >= 2f64.powi(63) {
        return None;
    }
    let (numerator, denominator) = (numerator as u64, denominator as u64);
    let (whole, part) = (numerator / denominator, numerator % denominator);
    let text = match (whole, part) {
        (_, 0) => whole.to_string(),
        (0, _) => format!("{part}/{denominator}"),
        _ => format!("{whole} {part}/{denominator}"),
    };
    Some(if value < 0.0 && text != "0" { format!("-{text}") } else { text })
}

fn is_time(unit: &str) -> bool {
    resolve_expression(unit).is_some_and(|u| matches!(u.kind, UnitKind::Factor(d, _) if d == duration::TIME))
}

/// Spelled out from an hour on, short below: `4 hours 32 minutes`, `5 min 30 s`.
/// Average months only appear next to years.
fn timespan(value: f64, unit: &str, places: usize, format: &NumberFormat) -> Option<String> {
    const YEAR: f64 = 31_556_952.0;
    const PARTS: [(f64, &str, &str, &str); 7] = [
        (YEAR, "yr", "yr", "yr"),
        (YEAR / 12.0, "mo", "mo", "mo"),
        (604_800.0, "week", "weeks", "wk"),
        (86_400.0, "day", "days", "d"),
        (3_600.0, "hour", "hours", "h"),
        (60.0, "minute", "minutes", "min"),
        (1.0, "second", "seconds", "s"),
    ];
    let UnitKind::Factor(_, seconds) = resolve_expression(unit)?.kind else { return None };
    let round = |value: f64, places: usize| {
        let scale = 10f64.powi(places as i32);
        (value * scale).round() / scale
    };
    let places = places.min(10);
    let mut rest = round((value * seconds).abs(), places.max(3));
    if rest.is_nan() || rest > 8.64e15 {
        return None;
    }
    let plain = format.without_compact_notation();
    let (is_long, has_months) = (rest >= 3_600.0, rest >= YEAR);
    let mut parts = Vec::new();
    for (size, one, many, short) in PARTS {
        if one == "mo" && !has_months {
            continue;
        }
        let count = (rest / size).floor();
        if count > 0.0 {
            rest -= count * size;
            let name = if !is_long { short } else if count == 1.0 { one } else { many };
            let count = (count as u64).to_string();
            let count = if format.display_grouping { group(&count, format.grouping_separator) } else { count };
            parts.push(format!("{count} {name}"));
        }
    }
    let milliseconds = round(rest * 1000.0, places);
    if milliseconds > 0.0 && milliseconds < 1000.0 {
        parts.push(format!("{} ms", display_value(milliseconds, places, &plain)));
    }
    if parts.is_empty() {
        return Some("0 s".into());
    }
    Some(format!("{}{}", if value < 0.0 { "-" } else { "" }, parts.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(notation: Notation) -> Presentation {
        Presentation { notation, ..Default::default() }
    }

    #[test]
    fn shows_notations() {
        let legacy = NumberFormat::legacy();
        let pattern = || Notation::Custom(Box::new(Pattern::parse("0.00").unwrap()));
        for (notation, value, text) in [
            (Notation::Scientific, 123456.0, "1.235e+5"),
            (Notation::Scientific, 9.9996, "1e+1"),
            (Notation::Engineering, 123456.0, "123.456e+3"),
            (Notation::Engineering, 999.9999, "1e+3"),
            (Notation::Engineering, -0.012, "-12e-3"),
            (Notation::Fraction { max_denominator: 16 }, 1.5, "1 1/2"),
            (Notation::Fraction { max_denominator: 16 }, -0.333333, "-1/3"),
            (Notation::Fraction { max_denominator: 8 }, 0.123, "0.123"),
            (Notation::Fraction { max_denominator: 16 }, -3.0, "-3"),
            (pattern(), 2.0, "2.00"),
        ] {
            assert_eq!(with(notation).number(value, 3, &legacy), text);
        }
    }

    #[test]
    fn places_signs_and_currencies() {
        let style = Presentation { negative: Negative::Parentheses, currency: CurrencyPlace::AfterSpaced, ..Default::default() };
        let format = NumberFormat::legacy();
        assert_eq!(style.number(-5.0, 2, &format), "(5)");
        assert_eq!(style.money(-1234.5, "EUR", &format), "(1,234.50 €)");
        assert_eq!(style.money(3.0, "CHF", &format), "3.00 CHF");
        let percent = LineResult::Answer(Answer::Number { value: -0.05, unit: None, kind: NumericKind::Percent, fraction: None });
        assert_eq!(style.row(&percent, 2, &format).as_deref(), Some("(5%)"));
        let pattern = with(Notation::Custom(Box::new(Pattern::parse("0.0").unwrap())));
        assert_eq!(pattern.money(-5.0, "USD", &format), "-$5.0");
    }

    #[test]
    fn spells_out_times() {
        let format = NumberFormat::legacy();
        for (value, unit, text) in [
            (4.54, "h", "4 hours 32 minutes 24 seconds"),
            (72.0, "day", "10 weeks 2 days"),
            (330.0, "s", "5 min 30 s"),
            (-1.5, "yr", "-1 yr 6 mo"),
            (0.25, "s", "250 ms"),
            (0.0, "min", "0 s"),
        ] {
            assert_eq!(timespan(value, unit, 4, &format).as_deref(), Some(text));
        }
    }
}
