//! Pasted numbers in someone else's notation: `1,234.56` becomes `1.234,56`.

use crate::format::group;
use crate::region::NumberFormat;

/// Rewrites every number whose notation is beyond doubt and leaves the rest.
pub fn localize(text: &str, format: &NumberFormat) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        let before = rest[..start].chars().next_back().or(out.chars().next_back());
        let end = start + span(&rest[start..]);
        let is_free = !before.is_some_and(is_joined) && !rest[end..].starts_with(is_joined);
        let number = &rest[start..end];
        out += &rest[..start];
        match read(number, format).filter(|_| is_free) {
            Some((integer, decimals)) => {
                let is_grouped = format.display_grouping && integer.len() > 3;
                out += &if is_grouped { group(&integer, format.grouping_separator) } else { integer };
                if !decimals.is_empty() {
                    out.push(format.decimal_separator);
                    out += decimals;
                }
            }
            None => out += number,
        }
        rest = &rest[end..];
    }
    out + rest
}

fn is_joined(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ',' | '\u{a0}')
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\u{a0}' | '\u{202f}')
}

/// Digits with single separators between them. A space only joins exactly
/// three digits to at most three.
fn span(text: &str) -> usize {
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let mut end = digits(text);
    let mut can_group = end <= 3;
    while let Some(separator) = text[end..].chars().next() {
        let next = end + separator.len_utf8();
        let count = digits(&text[next..]);
        let joins = match separator {
            '.' | ',' => count > 0,
            c => is_space(c) && can_group && count == 3,
        };
        if !joins {
            break;
        }
        can_group &= count == 3;
        end = next + count;
    }
    end
}

/// The integer digits and the decimals. `None` when the number is plain, or
/// already reads well in `format`: `1.234` could be either.
fn read<'a>(number: &'a str, format: &NumberFormat) -> Option<(String, &'a str)> {
    let separators: Vec<(usize, char)> = number.char_indices().filter(|(_, c)| !c.is_ascii_digit()).collect();
    let &(last, sign) = separators.last()?;
    let tail = &number[last + sign.len_utf8()..];
    let others = &separators[..separators.len() - 1];
    let is_local = sign == format.decimal_separator || sign == format.grouping_separator;
    if is_local && others.is_empty() && tail.len() == 3 {
        return None;
    }
    let is_repeated = others.iter().any(|(_, c)| *c == sign);
    let is_decimal = matches!(sign, '.' | ',') && !is_repeated;
    let (integer, decimals) = if is_decimal { (&number[..last], tail) } else { (number, "") };
    let mut groups = integer.split(|c: char| !c.is_ascii_digit());
    let first = groups.next()?;
    let mut groups = groups.peekable();
    let has_groups = groups.peek().is_some();
    let kinds = integer.chars().filter(|c| !c.is_ascii_digit());
    let is_one_kind = kinds.clone().all(|c| Some(c) == kinds.clone().next());
    let is_sound = groups.all(|group| group.len() == 3) && is_one_kind && !(has_groups && first.len() > 3);
    let digits = integer.chars().filter(char::is_ascii_digit).collect();
    is_sound.then_some((digits, decimals))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::{NumberRegion, RegionalPreferences};

    #[test]
    fn converts_only_clear_numbers() {
        let format = |region| NumberFormat::resolve(Some(&RegionalPreferences { region, ..Default::default() }), (".", ","));
        let west = format(NumberRegion::WesternEurope);
        for (pasted, text) in [
            ("1,234.56", "1.234,56"),
            ("1,234,567", "1.234.567"),
            ("1.234.567,8", "1.234.567,8"),
            ("1 234 567.8", "1.234.567,8"),
            ("pay 1,234.50 now, 3.5 later", "pay 1.234,50 now, 3,5 later"),
            ("1.23,56", "1.23,56"),
            ("v1.2.3", "v1.2.3"),
            ("192.168.1.10", "192.168.1.10"),
            ("2026-01-05", "2026-01-05"),
            ("5 + 300", "5 + 300"),
            ("12345", "12345"),
            ("1.234 and 1,234", "1.234 and 1,234"),
        ] {
            assert_eq!(localize(pasted, &west), text, "{pasted}");
        }
        let east = format(NumberRegion::EasternEurope);
        assert_eq!(localize("$1,234.56\n9.5 1.234", &east), "$1\u{a0}234,56\n9,5 1,234");
        assert_eq!(localize("1.234,56", &format(NumberRegion::NorthAmerica)), "1,234.56");
    }
}
