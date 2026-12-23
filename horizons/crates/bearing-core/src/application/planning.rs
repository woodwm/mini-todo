use crate::domain::{Horizon, Placement};
use chrono::{Datelike, Duration, NaiveDate};

/// Why typed text is not one day. The message says what to type instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DateError {
    /// Numbers alone could put the day or the month first. Holds the readings that exist.
    Numeric {
        readings: Vec<String>,
        year: Option<i32>,
    },
    /// The month is shorter than the day asked for.
    NoSuchDay {
        month: &'static str,
        year: Option<i32>,
        day: u32,
    },
    /// The weekday typed with a date is not that date's weekday.
    WrongWeekday(NaiveDate),
    Unknown,
}

impl std::fmt::Display for DateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Numeric { readings, year } => {
                let mut readings = readings.join(" or ");
                if let Some(year) = year {
                    readings = format!("{readings} {year}");
                }
                // The line has to fit a small window, so long readings get fewer words.
                let lead = if readings.len() <= "1 feb or 2 jan".len() {
                    "Write the month as a word"
                } else {
                    "Use a month name"
                };
                write!(f, "{lead}: {readings}")
            }
            Self::NoSuchDay {
                month,
                year: Some(year),
                day,
            } => write!(f, "{month} {year} doesn't have {day} days"),
            Self::NoSuchDay { month, day, .. } => write!(f, "{month} doesn't have {day} days"),
            Self::WrongWeekday(date) => write!(f, "{}", date.format("%-d %b %Y is a %A")),
            Self::Unknown => f.write_str("Not a date. Try tomorrow, fri or 15 jan"),
        }
    }
}

impl std::error::Error for DateError {}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The day that typed text names, or `None`. See [`read_date`].
pub fn parse_date(text: &str, today: NaiveDate) -> Option<NaiveDate> {
    read_date(text, today).ok()
}

/// Reads a day typed as a word (`tomorrow`), a weekday (always the next one), an ISO date,
/// or a day and a month's name with an optional year and leading weekday (`wed 23 dec`).
/// Without a year it is the next time that date comes up, counting today.
pub fn read_date(text: &str, today: NaiveDate) -> Result<NaiveDate, DateError> {
    let text = text.to_lowercase();
    let words: Vec<_> = text.split_whitespace().collect();
    let text = words.join(" ");
    let date = match text.as_str() {
        "today" => today,
        "tomorrow" => today + Duration::days(1),
        "next week" => Horizon::Week.start(today).ok_or(DateError::Unknown)? + Duration::weeks(1),
        "weekend" | "this weekend" => {
            today
                + Duration::days((5 - today.weekday().num_days_from_monday() as i64).rem_euclid(7))
        }
        _ => {
            if let Ok(day) = text.parse::<chrono::Weekday>() {
                today
                    + Duration::days(
                        1 + (day.num_days_from_monday() as i64
                            - today.weekday().num_days_from_monday() as i64
                            - 1)
                        .rem_euclid(7),
                    )
            } else if let Ok(date) = text.parse() {
                date
            } else if let Some(error) = numeric(&text) {
                return Err(error);
            } else {
                day_and_month(&words, today)?
            }
        }
    };
    Placement::valid_date(date)
        .then_some(date)
        .ok_or(DateError::Unknown)
}

fn number(text: &str, digits: std::ops::RangeInclusive<usize>) -> Option<u32> {
    (digits.contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

// Without a year, a leap year's lengths, so that 29 February counts.
fn days_in(month: u32, year: Option<i32>) -> u32 {
    let year = year.unwrap_or(2000);
    (28..=31)
        .rev()
        .find(|day| NaiveDate::from_ymd_opt(year, month, *day).is_some())
        .unwrap_or(28)
}

fn no_such_day(month: u32, year: Option<i32>, day: u32) -> DateError {
    DateError::NoSuchDay {
        month: MONTHS[month as usize - 1],
        // Only 29 February depends on the year.
        year: year.filter(|_| month == 2 && day == 29),
        day,
    }
}

// Digits and separators only, such as 1/2, 31.2 or an impossible 2026-02-30.
fn numeric(text: &str) -> Option<DateError> {
    let separator = text.chars().find(|c| matches!(c, '/' | '.' | '-'))?;
    let parts: Vec<_> = text.split(separator).map(str::trim).collect();
    let values: Vec<u32> = parts
        .iter()
        .map(|part| number(part, 1..=4))
        .collect::<Option<_>>()?;
    if !(2..=3).contains(&values.len()) {
        return None;
    }
    // Each reading is a day and a month.
    let (year, readings) = if parts[0].len() == 4 {
        let [year, month, day] = values[..] else {
            return Some(DateError::Unknown);
        };
        // Year first with dashes is the ISO order, so this is a day that does not exist.
        if separator == '-' {
            return Some(if (1..=12).contains(&month) && day > 0 {
                no_such_day(month, Some(year as i32), day)
            } else {
                DateError::Unknown
            });
        }
        (Some(year as i32), vec![(day, month)])
    } else {
        let year = values
            .get(2)
            .map(|&year| year as i32 + if parts[2].len() <= 2 { 2000 } else { 0 });
        (year, vec![(values[0], values[1]), (values[1], values[0])])
    };
    let mut found = Vec::new();
    let mut too_long = None;
    for (day, month) in readings {
        if day == 0 || !(1..=12).contains(&month) {
            continue;
        }
        if day > days_in(month, year) {
            too_long.get_or_insert_with(|| no_such_day(month, year, day));
            continue;
        }
        let name = MONTHS[month as usize - 1][..3].to_lowercase();
        let reading = format!("{day} {name}");
        if !found.contains(&reading) {
            found.push(reading);
        }
    }
    Some(if found.is_empty() {
        too_long.unwrap_or(DateError::Unknown)
    } else {
        DateError::Numeric {
            readings: found,
            year,
        }
    })
}

fn day_and_month(words: &[&str], today: NaiveDate) -> Result<NaiveDate, DateError> {
    let weekday = words
        .first()
        .and_then(|word| word.trim_end_matches(',').parse::<chrono::Weekday>().ok());
    let words = &words[usize::from(weekday.is_some())..];
    let (day, month, year) = match *words {
        [day, month] => (day, month, None),
        [day, month, year] => (day, month, Some(year)),
        _ => return Err(DateError::Unknown),
    };
    let day = number(day, 1..=2)
        .filter(|day| *day > 0)
        .ok_or(DateError::Unknown)?;
    let month = MONTHS
        .iter()
        .position(|name| {
            let name = name.to_lowercase();
            month == name || month == &name[..3] || month == "sept" && name == "september"
        })
        .ok_or(DateError::Unknown)? as u32
        + 1;
    let year = year
        .map(|year| number(year, 4..=4).ok_or(DateError::Unknown))
        .transpose()?
        .map(|year| year as i32);
    if day > days_in(month, year) {
        return Err(no_such_day(month, year, day));
    }
    let on = |year| NaiveDate::from_ymd_opt(year, month, day);
    let date = match year {
        Some(year) => on(year),
        // Eight years always reach the next 29 February.
        None => (today.year()..=today.year() + 8)
            .filter_map(on)
            .find(|date| *date >= today),
    }
    .ok_or(DateError::Unknown)?;
    match weekday {
        // Bearing shows a day of this year without its year, also once it has passed.
        Some(weekday) if date.weekday() != weekday => on(today.year())
            .filter(|shown| year.is_none() && shown.weekday() == weekday)
            .ok_or(DateError::WrongWeekday(date)),
        _ => Ok(date),
    }
}

// The visible page determines the group. Move to the original target index
// so a downward drag lands after the target and an upward one before it.
pub fn reordered(mut group: Vec<i64>, from: i64, to: i64) -> Option<Vec<i64>> {
    if from == to {
        return None;
    }
    let source = group.iter().position(|id| *id == from)?;
    let target = group.iter().position(|id| *id == to)?;
    group.remove(source);
    group.insert(target, from);
    Some(group)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_cross_boundaries() {
        let day = "2026-12-31".parse().unwrap();
        assert_eq!(
            parse_date("Tomorrow", day).unwrap().to_string(),
            "2027-01-01"
        );
        assert_eq!(
            parse_date("next week", day).unwrap().to_string(),
            "2027-01-04"
        );
        assert_eq!(parse_date("Monday", day), parse_date("next week", day));
        assert!(parse_date("2026-02-29", day).is_none());
    }

    fn date(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[track_caller]
    fn reads(text: &str, today: &str, expected: &str) {
        assert_eq!(read_date(text, date(today)), Ok(date(expected)), "{text}");
    }

    #[track_caller]
    fn refuses(text: &str, today: &str, message: &str) {
        let error = read_date(text, date(today)).expect_err(text);
        assert_eq!(error.to_string(), message, "{text}");
    }

    #[test]
    fn a_day_and_month_name_is_the_next_one() {
        let today = "2026-12-23";
        for text in [
            "15 jan",
            "15 January",
            "  15   JAN  ",
            "15 jan 2027",
            "15 january 2027",
            "fri 15 jan",
            "Friday 15 January",
            "Fri, 15 Jan",
            "Fri 15 Jan 2027",
            "2027-01-15",
        ] {
            reads(text, today, "2027-01-15");
        }
        reads("23 dec", today, "2026-12-23");
        reads("22 dec", today, "2027-12-22");
        reads("31 dec", today, "2026-12-31");
        reads("1 jan", "2026-12-31", "2027-01-01");
        reads("31 jan", "2027-02-01", "2028-01-31");
        reads("15 jan 2020", today, "2020-01-15");
        for month in ["sep", "sept", "september"] {
            reads(&format!("1 {month}"), today, "2027-09-01");
        }
        reads("31 may", today, "2027-05-31");
    }

    #[test]
    fn a_leap_day_waits_for_a_leap_year() {
        reads("29 feb", "2026-12-23", "2028-02-29");
        reads("29 feb", "2028-02-29", "2028-02-29");
        reads("29 feb", "2028-03-01", "2032-02-29");
        reads("29 feb", "2097-01-01", "2104-02-29");
        reads("tue 29 feb", "2026-12-23", "2028-02-29");
        let message = "February 2027 doesn't have 29 days";
        refuses("29 feb 2027", "2026-12-23", message);
        refuses("2027-02-29", "2026-12-23", message);
    }

    #[test]
    fn impossible_and_contradictory_dates_say_why() {
        let today = "2026-12-23";
        refuses("31 feb", today, "February doesn't have 31 days");
        refuses("31 apr 2027", today, "April doesn't have 31 days");
        refuses("32 jan", today, "January doesn't have 32 days");
        refuses("2027-02-30", today, "February doesn't have 30 days");
        refuses("thu 23 dec 2026", today, "23 Dec 2026 is a Wednesday");
        refuses("mon 15 jan", today, "15 Jan 2027 is a Friday");
        for text in [
            "",
            "tomorro",
            "15",
            "jan 15",
            "15 janu",
            "0 jan",
            "15 jan 27",
            "115 jan",
            "15th jan",
            "15 jan 0000",
            "2027-13-01",
            "31/31",
            "1-2-3-4",
            "fri fri",
        ] {
            refuses(text, today, "Not a date. Try tomorrow, fri or 15 jan");
        }
    }

    #[test]
    fn numbers_alone_are_never_guessed() {
        let today = "2026-12-23";
        let word = "Write the month as a word: ";
        for (text, readings) in [
            ("1/2", "1 feb or 2 jan"),
            ("1.2", "1 feb or 2 jan"),
            ("1-2", "1 feb or 2 jan"),
            (" 1 / 2 ", "1 feb or 2 jan"),
            ("3/3", "3 mar"),
            ("25/12", "25 dec"),
            ("12/25", "25 dec"),
            ("2027/01/15", "15 jan 2027"),
        ] {
            refuses(text, today, &format!("{word}{readings}"));
        }
        for (text, readings) in [
            ("10/11", "10 nov or 11 oct"),
            ("1/2/2027", "1 feb or 2 jan 2027"),
            ("1/2/27", "1 feb or 2 jan 2027"),
        ] {
            refuses(text, today, &format!("Use a month name: {readings}"));
        }
        refuses("31/2", today, "February doesn't have 31 days");
    }

    // Bearing shows a single day as "Wed 23 Dec", adding the year when it is not this one,
    // and the core's subtitles put a comma after the weekday.
    #[test]
    fn displayed_days_read_back() {
        for today in ["2026-12-23", "2028-02-29", "2027-01-01"] {
            let today = date(today);
            for offset in -800..800 {
                let day = today + Duration::days(offset);
                let year = if day.year() == today.year() {
                    ""
                } else {
                    " %Y"
                };
                for format in [format!("%a %-d %b{year}"), format!("%a, %-d %b{year}")] {
                    let shown = day.format(&format).to_string();
                    assert_eq!(read_date(&shown, today), Ok(day), "{shown} on {today}");
                }
                let shown = day.format("%-d %b %Y").to_string();
                assert_eq!(read_date(&shown, today), Ok(day), "{shown}");
                assert_eq!(read_date(&day.to_string(), today), Ok(day));
            }
        }
    }

    #[test]
    fn editor_schedule_limits_match_mutation_inputs() {
        use crate::domain::{Repeat, Schedule};
        let day = "2028-02-29".parse().unwrap();
        assert!(parse_date("0000-01-01", day).is_none());
        let place = Placement::new(Horizon::Today, day);
        let timed = Schedule::new(place, 0, Some((1395, 1440)), Repeat::Weekly).unwrap();
        assert_eq!(timed.block, Some((1395, 1440)));
        assert_eq!(timed.repeat, Repeat::Weekly);
        assert_eq!(timed.anchor, None);
        for (days, block, repeat) in [
            (0, Some((660, 660)), Repeat::Off),
            (0, Some((540, 1441)), Repeat::Off),
            (1, Some((540, 660)), Repeat::Off),
            (1, None, Repeat::Daily),
        ] {
            assert!(Schedule::new(place, days, block, repeat).is_err());
        }
        let span = |place| Schedule::new(place, 1, None, Repeat::Off);
        assert!(span(place).is_ok());
        assert!(
            span(Placement::new(
                Horizon::Today,
                "9999-12-31".parse().unwrap()
            ))
            .is_err()
        );
        assert!(
            Schedule::new(Placement::new(Horizon::Year, day), 0, None, Repeat::Weekly).is_err()
        );
    }

    #[test]
    fn weekend_includes_today_but_named_weekday_always_advances() {
        let saturday = "2026-01-03".parse().unwrap();
        assert_eq!(parse_date(" This Weekend ", saturday), Some(saturday));
        assert_eq!(
            parse_date("Saturday", saturday),
            Some(saturday + Duration::weeks(1))
        );
    }

    #[test]
    fn reorder_uses_original_target_index_in_both_directions() {
        assert_eq!(reordered(vec![1, 2, 3], 1, 3), Some(vec![2, 3, 1]));
        assert_eq!(reordered(vec![1, 2, 3], 3, 1), Some(vec![3, 1, 2]));
    }

    #[test]
    fn reorder_requires_distinct_members_of_the_same_group() {
        assert_eq!(reordered(vec![1, 2], 1, 1), None);
        assert_eq!(reordered(vec![1, 2], 3, 2), None);
        assert_eq!(reordered(vec![1, 2], 2, 3), None);
    }
}
