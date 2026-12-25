use super::marks::Language;
use serde::{Deserialize, Serialize};

/// A calendar day, counted from 1970-01-01 in the Gregorian calendar. The presets take dates as text (`2027-04-01`) and need only their
/// order, their distance and the periods they lie in, so this file does the arithmetic and no date library is added.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Day(pub(super) i64);

/// The length of one column of a schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleScale { Week, Month, Quarter }

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

fn leap(year: i64) -> bool { year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) }

fn month_length(year: i64, month: i64) -> i64 {
    match month { 2 => if leap(year) { 29 } else { 28 }, 4 | 6 | 9 | 11 => 30, _ => 31 }
}

/// The number that `value` writes with exactly `length` ASCII digits.
fn digits(value: &str, length: usize) -> Option<i64> { (value.len() == length && value.bytes().all(|byte| byte.is_ascii_digit())).then(|| value.parse().ok()).flatten() }

impl Day {
    pub(super) fn new(year: i64, month: i64, day: i64) -> Self {
        // Years start in March here, so that the leap day is the last day of a year and the lengths of the months follow one formula.
        let year = if month <= 2 { year - 1 } else { year };
        let era = year.div_euclid(400);
        let of_era = year.rem_euclid(400);
        let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
        Self(era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468)
    }

    /// `YYYY-MM-DD`, and only where that day exists.
    pub(super) fn parse(value: &str) -> Option<Self> {
        let mut parts = value.split('-');
        let (year, month, day) = (digits(parts.next()?, 4)?, digits(parts.next()?, 2)?, digits(parts.next()?, 2)?);
        (parts.next().is_none() && year >= 1900 && (1..=12).contains(&month) && (1..=month_length(year, month)).contains(&day)).then(|| Self::new(year, month, day))
    }

    /// The first day of `YYYY-MM`.
    pub(super) fn parse_month(value: &str) -> Option<Self> {
        let (year, month) = value.split_once('-')?;
        let (year, month) = (digits(year, 4)?, digits(month, 2)?);
        (year >= 1900 && (1..=12).contains(&month)).then(|| Self::new(year, month, 1))
    }

    /// Year, month and day of the month.
    pub(super) fn civil(self) -> (i64, i64, i64) {
        let days = self.0 + 719_468;
        let of_era = days.rem_euclid(146_097);
        let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let shifted = (5 * of_year + 2) / 153;
        let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
        (days.div_euclid(146_097) * 400 + year_of_era + i64::from(month <= 2), month, of_year - (153 * shifted + 2) / 5 + 1)
    }

    /// The first day of the period of `scale` that holds this day. Weeks start on Monday.
    pub(super) fn period(self, scale: ScheduleScale) -> Self {
        let (year, month, _) = self.civil();
        match scale {
            // 1970-01-01 was a Thursday.
            ScheduleScale::Week => Self(self.0 - (self.0 + 3).rem_euclid(7)),
            ScheduleScale::Month => Self::new(year, month, 1),
            ScheduleScale::Quarter => Self::new(year, (month - 1) / 3 * 3 + 1, 1),
        }
    }

    /// The first day of the period after the one that holds this day.
    pub(super) fn next(self, scale: ScheduleScale) -> Self {
        let first = self.period(scale);
        let months = match scale { ScheduleScale::Week => return Self(first.0 + 7), ScheduleScale::Month => 1, ScheduleScale::Quarter => 3 };
        let (year, month, _) = first.civil();
        if month + months > 12 { Self::new(year + 1, month + months - 12, 1) } else { Self::new(year, month + months, 1) }
    }

    /// The day as a slide shows it: `15 May` or `5月15日`, with the year where `year` asks for it.
    pub(super) fn show(self, language: Language, with_year: bool) -> String {
        let (year, month, day) = self.civil();
        match (language, with_year) {
            (Language::English, false) => format!("{day} {}", MONTHS[month as usize - 1]),
            (Language::English, true) => format!("{day} {} {year}", MONTHS[month as usize - 1]),
            (Language::Japanese, false) => format!("{month}月{day}日"),
            (Language::Japanese, true) => format!("{year}年{month}月{day}日"),
        }
    }

    pub(super) fn show_month(self, language: Language, with_year: bool) -> String {
        let (year, month, _) = self.civil();
        match (language, with_year) {
            (Language::English, false) => MONTHS[month as usize - 1].into(),
            (Language::English, true) => format!("{} {year}", MONTHS[month as usize - 1]),
            (Language::Japanese, false) => format!("{month}月"),
            (Language::Japanese, true) => format!("{year}年{month}月"),
        }
    }

    pub(super) fn show_year(self, language: Language) -> String {
        let (year, _, _) = self.civil();
        if language == Language::Japanese { format!("{year}年") } else { year.to_string() }
    }
}

/// A date or a month as a slide shows it; any other text (`Q3`, `Spring`) as it is written.
pub(super) fn shown(value: &str, language: Language, with_year: bool) -> String {
    if let Some(day) = Day::parse(value) { return day.show(language, with_year); }
    Day::parse_month(value).map_or_else(|| value.into(), |month| month.show_month(language, with_year))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_follow_the_calendar_through_leap_years_and_year_ends() {
        for (value, days) in [("1970-01-01", 0), ("1969-12-31", -1), ("2000-02-29", 11_016), ("2000-03-01", 11_017), ("2024-02-29", 19_782), ("2027-01-01", 20_819)] {
            let day = Day::parse(value).unwrap();
            assert_eq!(day.0, days, "{value}");
            let (year, month, of_month) = day.civil();
            assert_eq!(format!("{year:04}-{month:02}-{of_month:02}"), value);
        }
        // Every day of eight years is one after the day before and comes back from its number.
        let first = Day::parse("2095-01-01").unwrap();
        for offset in 0..2922 {
            let day = Day(first.0 + offset);
            let (year, month, of_month) = day.civil();
            assert_eq!(Day::new(year, month, of_month), day);
        }
        for value in ["2027-02-29", "2100-02-29", "2027-04-31", "2027-13-01", "2027-00-10", "2027-1-01", "27-01-01", "2027/01/01", "2027-01-01T00", "2027-01-", "", "+027-01-01"] {
            assert_eq!(Day::parse(value), None, "{value}");
        }
    }

    #[test]
    fn periods_start_on_mondays_months_and_quarters() {
        let day = |value: &str| Day::parse(value).unwrap();
        for (value, scale, first, next) in [
            ("2027-04-01", ScheduleScale::Week, "2027-03-29", "2027-04-05"), ("2027-03-29", ScheduleScale::Week, "2027-03-29", "2027-04-05"),
            ("2028-01-01", ScheduleScale::Week, "2027-12-27", "2028-01-03"), ("2028-02-29", ScheduleScale::Month, "2028-02-01", "2028-03-01"),
            ("2027-12-31", ScheduleScale::Month, "2027-12-01", "2028-01-01"), ("2027-11-15", ScheduleScale::Quarter, "2027-10-01", "2028-01-01"),
            ("2027-03-31", ScheduleScale::Quarter, "2027-01-01", "2027-04-01"),
        ] {
            assert_eq!(day(value).period(scale), day(first), "{value}");
            assert_eq!(day(value).next(scale), day(next), "{value}");
        }
    }

    #[test]
    fn dates_are_written_in_the_language_of_the_part() {
        assert_eq!(shown("2027-05-15", Language::English, false), "15 May");
        assert_eq!(shown("2027-05-15", Language::Japanese, true), "2027年5月15日");
        assert_eq!(shown("2027-05", Language::English, true), "May 2027");
        assert_eq!(shown("2027-05", Language::Japanese, false), "5月");
        assert_eq!(shown("Q3", Language::Japanese, true), "Q3");
    }
}
