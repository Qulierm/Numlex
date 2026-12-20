//! Calendar dates without times: `May 5 + 43 days`, `easter 2027`.

/// A day of the calendar people used: Julian until 4 October 1582,
/// Gregorian from 15 October.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i64,
    pub month: i64,
    pub day: i64,
}

/// Day numbers count from 1 January 1970.
const FIRST_GREGORIAN_DAY: i64 = -141_427;

/// Both calendars repeat after an era: 400 Gregorian years, 4 Julian ones.
fn era(gregorian: bool) -> (i64, i64) {
    if gregorian { (400, 146_097) } else { (4, 1_461) }
}

impl Date {
    pub fn new(year: i64, month: i64, day: i64) -> Date {
        Date { year, month, day }
    }

    pub fn day_number(self) -> i64 {
        let gregorian = self.day_number_in(true);
        if gregorian >= FIRST_GREGORIAN_DAY { gregorian } else { self.day_number_in(false) }
    }

    /// Years start in March here, so a leap day ends one.
    fn day_number_in(self, gregorian: bool) -> i64 {
        let (years, days) = era(gregorian);
        let y = self.year - i64::from(self.month <= 2);
        let in_era = y.rem_euclid(years);
        let day_of_year = (153 * ((self.month + 9) % 12) + 2) / 5 + self.day - 1;
        let centuries = if gregorian { in_era / 100 } else { 0 };
        let shift = if gregorian { 719_468 } else { 719_470 };
        y.div_euclid(years) * days + in_era * 365 + in_era / 4 - centuries + day_of_year - shift
    }

    pub fn from_day_number(number: i64) -> Date {
        let gregorian = number >= FIRST_GREGORIAN_DAY;
        let (years, days) = era(gregorian);
        let shifted = number + if gregorian { 719_468 } else { 719_470 };
        let in_era = shifted.rem_euclid(days);
        let year = if gregorian {
            (in_era - in_era / 1_460 + in_era / 36_524 - in_era / 146_096) / 365
        } else {
            (in_era - in_era / 1_460) / 365
        };
        let centuries = if gregorian { year / 100 } else { 0 };
        let day_of_year = in_era - (365 * year + year / 4 - centuries);
        let month = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * month + 2) / 5 + 1;
        let month = if month < 10 { month + 3 } else { month - 9 };
        let year = shifted.div_euclid(days) * years + year + i64::from(month <= 2);
        Date { year, month, day }
    }

    pub fn plus_days(self, days: i64) -> Date {
        Date::from_day_number(self.day_number() + days)
    }

    /// 31 January plus one month is the last day of February.
    pub fn plus_months(self, months: i64) -> Date {
        let total = self.year * 12 + self.month - 1 + months;
        let (year, month) = (total.div_euclid(12), total.rem_euclid(12) + 1);
        let next = if month == 12 { Date::new(year + 1, 1, 1) } else { Date::new(year, month + 1, 1) };
        let last = next.plus_days(-1).day;
        Date::from_day_number(Date::new(year, month, self.day.min(last)).day_number())
    }
}

const MONTHS: [&str; 12] = [
    "january", "february", "march", "april", "may", "june", "july", "august", "september",
    "october", "november", "december",
];

/// `mar`, `March`, `sept`.
pub fn month_named(word: &str) -> Option<i64> {
    let word = word.to_lowercase();
    if word == "sept" {
        return Some(9);
    }
    let i = MONTHS.iter().position(|m| *m == word || (word.len() == 3 && m.starts_with(&word)))?;
    Some(i as i64 + 1)
}

pub fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 31,
    }
}

/// Western Easter, by the anonymous Gregorian algorithm.
pub fn easter(year: i64) -> Option<Date> {
    if !(1583..=4099).contains(&year) {
        return None;
    }
    let (a, b, c) = (year % 19, year / 100, year % 100);
    let g = (b - (b + 8) / 25 + 1) / 3;
    let h = (19 * a + b - b / 4 - g + 15) % 30;
    let l = (32 + 2 * (b % 4) + 2 * (c / 4) - h - c % 4) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let n = h + l - 7 * m + 114;
    Some(Date::new(year, n / 31, n % 31 + 1))
}

pub struct DateAnswer {
    pub date: Date,
    /// The year was typed, or the result left the current one.
    pub show_year: bool,
}

/// `None` when the line does not start with a date, an error when it does and
/// the rest makes no sense.
pub fn evaluate(line: &str, today: Date) -> Option<Result<DateAnswer, ()>> {
    let words: Vec<&str> = line.split([' ', '\t']).filter(|w| !w.is_empty()).collect();
    let (start, has_year, used) = match read_date(&words, today)? {
        Ok(read) => read,
        Err(()) => return Some(Err(())),
    };
    let is_named = matches!(words[0].to_lowercase().as_str(), "easter" | "christmas" | "xmas");
    let rest = &words[used..];
    // `christmas dinner` is prose, `May 5 dinner` a mistake.
    if is_named && rest.first().is_some_and(|w| *w != "+" && *w != "-") {
        return None;
    }
    Some(shift(start, rest).ok_or(()).map(|date| DateAnswer {
        show_year: has_year || date.year != start.year,
        date,
    }))
}

type Read = (Date, bool, usize);

/// The date, whether its year was typed and the words it takes.
fn read_date(words: &[&str], today: Date) -> Option<Result<Read, ()>> {
    let integer = |i: usize| words.get(i)?.parse::<i64>().ok();
    let year = |i: usize| integer(i).filter(|_| words[i].chars().count() == 4);
    let dated = |i: usize, date: &dyn Fn(i64) -> Option<Date>| {
        let typed = year(i);
        let date = date(typed.unwrap_or(today.year)).ok_or(())?;
        Ok((date, typed.is_some(), i + usize::from(typed.is_some())))
    };
    let first = words.first()?.to_lowercase();
    let relative = match first.as_str() {
        "yesterday" => Some(-1),
        "today" => Some(0),
        "tomorrow" => Some(1),
        _ => None,
    };
    if let Some(days) = relative {
        return Some(Ok((today.plus_days(days), false, 1)));
    }
    if first == "easter" {
        return Some(dated(1, &easter));
    }
    if first == "christmas" || first == "xmas" {
        let day = first == "christmas" && words.get(1).is_some_and(|w| w.eq_ignore_ascii_case("day"));
        return Some(dated(1 + usize::from(day), &|y| Some(Date::new(y, 12, 25))));
    }
    if let Some(month) = month_named(&first) {
        let day = words.get(1)?;
        if let Ok(day) = day.strip_suffix(',').unwrap_or(day).parse() {
            if words.get(2).is_some_and(|w| w.starts_with(',')) {
                return Some(Err(()));
            }
            let signed = words.get(2).is_some_and(|w| w.starts_with(['+', '-']));
            let date = Date::new(today.year, month, day);
            return Some(if signed { Ok((date, false, 2)) } else { dated(2, &|y| Some(Date::new(y, month, day))) });
        }
        return None;
    }
    let (day, month) = (integer(0)?, month_named(words.get(1)?)?);
    Some(dated(2, &|y| Some(Date::new(y, month, day))))
}

/// Applies `+ 2 weeks 3 days`: one sign for all the amounts after it.
fn shift(start: Date, words: &[&str]) -> Option<Date> {
    let sign = match words.first() {
        None => 0,
        Some(&"+") => 1,
        Some(&"-") => -1,
        Some(_) => return None,
    };
    let amounts = words.get(1..).unwrap_or(&[]);
    let valid = (1..=9999).contains(&start.year)
        && (1..=12).contains(&start.month)
        && (1..=days_in_month(start.year, start.month)).contains(&start.day);
    if !valid || amounts.len() % 2 != 0 || (amounts.is_empty() && sign != 0) {
        return None;
    }
    let mut date = Date::from_day_number(start.day_number());
    for pair in amounts.chunks(2) {
        let number = pair[0].replace(',', "");
        let n: i64 = number.parse().ok().filter(|n: &i64| n.abs() <= 1_000_000)?;
        if number.len() > 7 {
            return None;
        }
        let n = sign * n;
        date = match pair[1].to_lowercase().as_str() {
            "day" | "days" => date.plus_days(n),
            "week" | "weeks" => date.plus_days(n * 7),
            "month" | "months" => date.plus_months(n),
            "year" | "years" => date.plus_months(n * 12),
            _ => return None,
        };
    }
    (1..=9999).contains(&date.year).then_some(date)
}

const SHORT_MONTHS: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// `Jun 17`, `Jun 17, 2027`.
pub fn display(date: Date, show_year: bool) -> String {
    if !(1..=12).contains(&date.month) {
        return String::new();
    }
    let month = SHORT_MONTHS[date.month as usize - 1];
    if show_year { format!("{month} {}, {}", date.day, date.year) } else { format!("{month} {}", date.day) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_numbers_round_trip_across_the_calendar_reform() {
        assert_eq!(Date::new(1970, 1, 1).day_number(), 0);
        assert_eq!(Date::new(1582, 10, 15).day_number(), FIRST_GREGORIAN_DAY);
        assert_eq!(Date::new(1582, 10, 4).day_number(), FIRST_GREGORIAN_DAY - 1);
        for number in (-720_000..2_000_000).step_by(37) {
            assert_eq!(Date::from_day_number(number).day_number(), number);
        }
    }

    #[test]
    fn months_end_on_their_last_day() {
        assert_eq!(Date::new(2027, 1, 31).plus_months(1), Date::new(2027, 2, 28));
        assert_eq!(Date::new(2028, 2, 29).plus_months(-12), Date::new(2027, 2, 28));
        assert_eq!(easter(2027), Some(Date::new(2027, 3, 28)));
    }
}
