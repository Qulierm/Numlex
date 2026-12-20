//! Number patterns such as `#,##0.00`. Up to three sections, separated by
//! `;`, are for positive, negative and zero values. Text in apostrophes is
//! copied, `''` inside it is an apostrophe.

use crate::region::NumberFormat;

const LONGEST: usize = 96;
const MOST_DECIMALS: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    positive: Section,
    negative: Option<Section>,
    zero: Option<Section>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Section {
    prefix: String,
    suffix: String,
    required: usize,
    has_point: bool,
    decimals: usize,
    optional_decimals: usize,
    /// Digits in the last group, and in the groups before it.
    groups: Option<(usize, usize)>,
    currency: Option<Side>,
    /// `%` or `‰`, with how many places the point moves.
    scale: Option<(char, usize)>,
    /// How many digits the exponent has at least, and whether `+` shows.
    exponent: Option<(usize, bool)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Before,
    After,
}

impl Pattern {
    pub fn parse(text: &str) -> Option<Pattern> {
        if text.chars().count() > LONGEST {
            return None;
        }
        let mut sections = vec![(Section::default(), String::new())];
        let mut chars = text.chars().peekable();
        let mut quoted = false;
        while let Some(c) = chars.next() {
            let (section, digits) = sections.last_mut()?;
            match c {
                '\'' if quoted && chars.next_if_eq(&'\'').is_some() => section.literal(digits).push('\''),
                '\'' => quoted = !quoted,
                c if quoted => section.literal(digits).push(c),
                ';' => sections.push(Default::default()),
                c => digits.push(c),
            }
        }
        if quoted || sections.len() > 3 {
            return None;
        }
        let mut sections = sections.into_iter().map(|(section, digits)| {
            let is_absent = digits.is_empty() && section == Section::default();
            if is_absent { Some(None) } else { section.read(&digits).map(Some) }
        });
        let pattern = Pattern {
            positive: sections.next()???,
            negative: sections.next().unwrap_or(Some(None))?,
            zero: sections.next().unwrap_or(Some(None))?,
        };
        Some(pattern)
    }

    /// Whether the pattern says where the currency goes.
    pub fn has_currency(&self) -> bool {
        [Some(&self.positive), self.negative.as_ref(), self.zero.as_ref()]
            .into_iter()
            .flatten()
            .any(|s| s.currency.is_some())
    }

    /// The text without a sign, and whether the value still needs one.
    pub fn render(&self, value: f64, currency: &str, format: &NumberFormat) -> (String, bool) {
        if value == 0.0 {
            return (self.zero.as_ref().unwrap_or(&self.positive).render(0.0, currency, format), false);
        }
        match &self.negative {
            Some(negative) if value < 0.0 => (negative.render(-value, currency, format), false),
            _ => {
                let text = self.positive.render(value.abs(), currency, format);
                let is_negative = value < 0.0 && text.contains(|c| matches!(c, '1'..='9'));
                (text, is_negative)
            }
        }
    }
}

impl Section {
    /// Where quoted text goes: in front of the digits or behind them.
    fn literal(&mut self, digits: &str) -> &mut String {
        if digits.is_empty() { &mut self.prefix } else { &mut self.suffix }
    }

    fn read(mut self, text: &str) -> Option<Section> {
        let count = |c: char| text.matches(c).count();
        if count('%') + count('‰') > 1 || count('¤') > 1 || count('.') > 1 {
            return None;
        }
        self.scale = match () {
            () if count('%') == 1 => Some(('%', 2)),
            () if count('‰') == 1 => Some(('‰', 3)),
            () => None,
        };
        self.currency = text.find('¤').map(|at| match text.find(['0', '#']) {
            Some(digit) if at < digit => Side::Before,
            _ => Side::After,
        });
        let mut body = text;
        if let Some((before, exponent)) = text.split_once(['E', 'e']) {
            let digits = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
            let is_valid = matches!(digits.len(), 1..=2) && digits.bytes().all(|b| b.is_ascii_digit());
            if !is_valid || self.scale.is_some() || self.currency.is_some() {
                return None;
            }
            self.exponent = Some((digits.len(), exponent.starts_with('+')));
            body = before;
        }
        let body: String = body.chars().filter(|c| !matches!(c, '%' | '‰' | '¤')).collect();
        let (integer, decimals) = match body.split_once('.') {
            Some((integer, decimals)) => {
                self.has_point = true;
                (integer, decimals)
            }
            None => (&body[..], ""),
        };
        let places: String = integer.chars().filter(|c| *c != ',').collect();
        self.required = places.trim_start_matches('#').len();
        self.decimals = decimals.trim_end_matches('#').len();
        self.optional_decimals = decimals.len() - self.decimals;
        let all = |text: &str, c: u8| text.bytes().all(|b| b == c);
        let is_valid = all(places.trim_start_matches('#'), b'0')
            && all(decimals.trim_end_matches('#'), b'0')
            && decimals.len() <= MOST_DECIMALS
            && !(places.is_empty() && decimals.is_empty());
        if integer.contains(',') {
            self.groups = Some(groups(integer)?);
        }
        is_valid.then_some(self)
    }

    fn render(&self, magnitude: f64, currency: &str, format: &NumberFormat) -> String {
        let number = match self.exponent {
            Some((digits, plus)) => self.with_exponent(magnitude, digits, plus, format),
            None => self.plain(magnitude, format),
        };
        let symbol = |side| if self.currency == Some(side) { currency } else { "" };
        let scale = self.scale.map(|(sign, _)| sign.to_string()).unwrap_or_default();
        format!("{}{}{number}{scale}{}{}", self.prefix, symbol(Side::Before), symbol(Side::After), self.suffix)
    }

    fn plain(&self, magnitude: f64, format: &NumberFormat) -> String {
        let places = self.decimals + self.optional_decimals;
        let scaled = magnitude * 10f64.powi(self.scale.map_or(0, |(_, places)| places as i32));
        let text = round_half_up(scaled, places);
        let (integer, decimals) = text.split_once('.').unwrap_or((&text, ""));
        let integer = format!("{:0>1$}", integer.trim_start_matches('0'), self.required.max(1));
        let integer = match self.groups {
            Some((last, others)) => group(&integer, last, others, format.grouping_separator),
            None => integer,
        };
        format!("{integer}{}", self.decimal_part(decimals, format))
    }

    fn with_exponent(&self, magnitude: f64, digits: usize, plus: bool, format: &NumberFormat) -> String {
        let places = self.decimals + self.optional_decimals;
        // Without required digits the exponent is a multiple of three.
        let whole = |exponent: i32| match self.required {
            0 => exponent.rem_euclid(3) as usize + 1,
            required => required,
        };
        let (mantissa, exponent) = crate::format::mantissa(magnitude, places, whole);
        let (integer, decimals) = mantissa.split_once('.').unwrap_or((&mantissa, ""));
        let sign = match exponent {
            ..0 => "-",
            _ if plus => "+",
            _ => "",
        };
        let decimals = self.decimal_part(decimals, format);
        format!("{integer}{decimals}e{sign}{:0>digits$}", exponent.unsigned_abs())
    }

    fn decimal_part(&self, decimals: &str, format: &NumberFormat) -> String {
        let (required, optional) = decimals.split_at(self.decimals.min(decimals.len()));
        let shown = format!("{required}{}", optional.trim_end_matches('0'));
        // `#,##0.` keeps its point, as `0.00` keeps its zeros.
        let is_bare = shown.is_empty() && (!self.has_point || self.optional_decimals > 0);
        if is_bare { shown } else { format!("{}{shown}", format.decimal_separator) }
    }
}

/// `#,##0` groups by three, `#,##,##0` by two after the first three.
fn groups(integer: &str) -> Option<(usize, usize)> {
    let sizes: Vec<usize> = integer.rsplit(',').map(str::len).collect();
    let (first, rest) = sizes.split_first()?;
    let (leading, middle) = rest.split_last()?;
    let others = *middle.first().unwrap_or(first);
    let is_valid = (1..=3).contains(first)
        && (1..=3).contains(&others)
        && middle.iter().all(|size| *size == others)
        && *leading <= others
        && (*leading > 0 || !middle.is_empty());
    is_valid.then_some((*first, others))
}

fn group(digits: &str, last: usize, others: usize, separator: char) -> String {
    let Some(rest) = digits.len().checked_sub(last).filter(|rest| *rest > 0) else {
        return digits.to_owned();
    };
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        let is_start = i == rest || (i < rest && (rest - i) % others == 0);
        if i > 0 && is_start {
            out.push(separator);
        }
        out.push(digit);
    }
    out
}

/// Halves go up, as people round: 0.125 is 0.13 and 2.675 is 2.68.
fn round_half_up(value: f64, places: usize) -> String {
    let text = format!("{value:.*}", places + 2);
    let (kept, rest) = text.split_at(text.len() - 2);
    let mut digits: Vec<u8> = kept.bytes().filter(u8::is_ascii_digit).collect();
    if rest.as_bytes()[0] >= b'5' {
        let nines = digits.iter().rev().take_while(|d| **d == b'9').count();
        let keep = digits.len() - nines;
        digits[keep..].fill(b'0');
        match keep.checked_sub(1) {
            Some(i) => digits[i] += 1,
            None => digits.insert(0, b'1'),
        }
    }
    let (integer, decimals) = digits.split_at(digits.len() - places);
    format!("{}.{}", String::from_utf8_lossy(integer), String::from_utf8_lossy(decimals))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(pattern: &str, value: f64) -> String {
        let (text, is_negative) = Pattern::parse(pattern).expect(pattern).render(value, "$", &NumberFormat::legacy());
        if is_negative { format!("-{text}") } else { text }
    }

    #[test]
    fn renders_patterns() {
        for (pattern, value, text) in [
            ("#,##0.00", 1234567.891, "1,234,567.89"),
            ("#,##0.00", 0.125, "0.13"),
            ("#,##,##0", 12345678.0, "1,23,45,678"),
            ("0.##", 1.0, "1"),
            ("0.0#", 2.5, "2.5"),
            ("000", 7.0, "007"),
            ("#.##", 0.5, "0.5"),
            ("0%", 0.256, "26%"),
            ("0.0‰", 0.0123, "12.3‰"),
            ("¤#,##0.00", -5.0, "-$5.00"),
            ("0.00;'('0.00')';'–'0", -5.0, "(5.00)"),
            ("0.00", -0.001, "0.00"),
            ("'it''s '0", 3.0, "it's 3"),
            ("0.00E+00", 123456.0, "1.23e+05"),
            ("0.00E0", 0.000129999, "1.30e-4"),
            ("##.0#E0", 12346.0, "12.35e3"),
        ] {
            assert_eq!(show(pattern, value), text, "{pattern}");
        }
        assert_eq!(show("0;;'none'#0", 0.0), "none0");
    }

    #[test]
    fn rejects_broken_patterns() {
        for pattern in ["", "abc", "0.0.0", "0#", "0.#0", "'open", "0;0;0;0", "0E000", "0%‰", "#,####0,", "'text'", "0 0"] {
            assert_eq!(Pattern::parse(pattern), None, "{pattern}");
        }
        assert_eq!(Pattern::parse(&"0".repeat(97)), None);
    }
}
