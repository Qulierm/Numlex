//! Regional number conventions, independent of the interface language.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NumberRegion {
    #[default]
    System,
    NorthAmerica,
    WesternEurope,
    EasternEurope,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegionalPreferences {
    pub region: NumberRegion,
    pub convert_foreign_on_paste: bool,
    pub show_thousands_separator: bool,
    pub use_compact_notation: bool,
}

impl Default for RegionalPreferences {
    fn default() -> Self {
        RegionalPreferences {
            region: NumberRegion::System,
            convert_foreign_on_paste: false,
            show_thousands_separator: true,
            use_compact_notation: false,
        }
    }
}

/// Separators threaded through parsing, display and the clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberFormat {
    pub decimal_separator: char,
    pub grouping_separator: char,
    /// Separators accepted in input besides `grouping_separator`.
    pub input_grouping: Vec<char>,
    pub display_grouping: bool,
    pub compact_notation: bool,
    pub convert_foreign_on_paste: bool,
    /// Sheets saved before regional settings existed: fractions stay
    /// ungrouped and every comma outside a call is a grouping comma.
    pub legacy: bool,
    /// The regional preset behind the separators, when one is known.
    /// The legacy context is `None` but still uses US conventions.
    pub region: Option<NumberRegion>,
    /// Clock presentation for temporal answers (`6:00 pm` or `18:00`).
    /// Legacy and North America use 12-hour; Western and Eastern Europe
    /// use 24-hour. The shell can override this through `TemporalContext`.
    pub clock_style: crate::temporal::ClockStyle,
}

impl NumberFormat {
    pub fn legacy() -> Self {
        NumberFormat {
            decimal_separator: '.',
            grouping_separator: ',',
            input_grouping: Vec::new(),
            display_grouping: true,
            compact_notation: false,
            convert_foreign_on_paste: false,
            legacy: true,
            region: None,
            clock_style: crate::temporal::ClockStyle::TwelveHour,
        }
    }

    /// The clock style the number preset implies.
    pub fn clock_style(&self) -> crate::temporal::ClockStyle {
        if self.legacy {
            return crate::temporal::ClockStyle::TwelveHour;
        }
        match self.region {
            Some(NumberRegion::NorthAmerica) => crate::temporal::ClockStyle::TwelveHour,
            Some(NumberRegion::WesternEurope) | Some(NumberRegion::EasternEurope) => {
                crate::temporal::ClockStyle::TwentyFourHour
            }
            // The system preset has no fixed locale in this crate. A
            // decimal-comma system is usually a 24-hour region; the shell
            // can pass the real locale hour cycle through TemporalContext.
            _ if self.decimal_separator == ',' => crate::temporal::ClockStyle::TwentyFourHour,
            _ => crate::temporal::ClockStyle::TwelveHour,
        }
    }

    /// The region a temporal context uses for automatic holiday
    /// resolution. The fixed presets mirror Swift's locale identifiers
    /// (en_US, de_DE, ru_RU); the legacy context is en_US.
    pub fn locale_region(&self) -> Option<&'static str> {
        if self.legacy {
            return Some("US");
        }
        match self.region {
            Some(NumberRegion::NorthAmerica) => Some("US"),
            Some(NumberRegion::WesternEurope) => Some("DE"),
            Some(NumberRegion::EasternEurope) => Some("RU"),
            _ => None,
        }
    }

    /// `system` holds the decimal and grouping separators the operating
    /// system reports; only the `System` region reads it.
    pub fn resolve(prefs: Option<&RegionalPreferences>, system: (&str, &str)) -> Self {
        let Some(prefs) = prefs else { return Self::legacy() };
        let (decimal, grouping, input) = match prefs.region {
            NumberRegion::System => system_separators(system),
            NumberRegion::NorthAmerica => ('.', ',', vec![]),
            NumberRegion::WesternEurope => (',', '.', vec![]),
            NumberRegion::EasternEurope => (',', '\u{a0}', vec!['\u{a0}', ' ']),
        };
        let format = NumberFormat {
            decimal_separator: decimal,
            grouping_separator: grouping,
            input_grouping: input,
            display_grouping: prefs.show_thousands_separator,
            compact_notation: prefs.use_compact_notation,
            convert_foreign_on_paste: prefs.convert_foreign_on_paste,
            legacy: false,
            region: match prefs.region {
                NumberRegion::System => None,
                other => Some(other),
            },
            clock_style: crate::temporal::ClockStyle::default(),
        };
        let clock_style = format.clock_style();
        NumberFormat { clock_style, ..format }
    }

    pub fn decimal_comma(&self) -> bool {
        self.decimal_separator == ','
    }

    /// `;` when the comma is already the decimal separator.
    pub fn argument_separator(&self) -> char {
        if self.decimal_comma() { ';' } else { ',' }
    }

    /// Copies always carry the full value, even when the row shows `100k`.
    pub fn without_compact_notation(&self) -> Self {
        NumberFormat { compact_notation: false, ..self.clone() }
    }
}

/// Only separators the engine can read back may be shown, so separators of
/// scripts with their own digits become the ASCII pair.
fn system_separators((decimal, grouping): (&str, &str)) -> (char, char, Vec<char>) {
    let decimal = if decimal == "," { ',' } else { '.' };
    let fallback = if decimal == ',' { '.' } else { ',' };
    let mut chars = grouping.chars();
    let (Some(first), rest) = (chars.next(), chars.next()) else {
        return (decimal, fallback, vec![]);
    };
    let readable = [',', '.', ' ', '\'', '\u{2019}', '\u{a0}', '\u{202f}'];
    let usable = rest.is_none() && readable.contains(&first) && first != decimal;
    let group = if usable { first } else { fallback };
    // Both apostrophes type the Swiss separator.
    let input = match group {
        '\'' | '\u{2019}' => vec!['\u{2019}', '\''],
        _ => vec![group],
    };
    (decimal, group, input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_system_separators() {
        assert_eq!(system_separators((".", ",")), ('.', ',', vec![',']));
        assert_eq!(system_separators((",", "\u{202f}")), (',', '\u{202f}', vec!['\u{202f}']));
        assert_eq!(system_separators((".", "\u{2019}")), ('.', '\u{2019}', vec!['\u{2019}', '\'']));
        assert_eq!(system_separators(("٫", "٬")), ('.', ',', vec![',']));
        assert_eq!(system_separators((",", "")), (',', '.', vec![]));
    }
}
