use crate::domain::Horizon;
use chrono::{Datelike, Duration, NaiveDate};

pub(crate) fn parse_date(text: &str, today: NaiveDate) -> Option<NaiveDate> {
    let text = text.trim().to_lowercase();
    let date = match text.as_str() {
        "today" => today,
        "tomorrow" => today + Duration::days(1),
        "next week" => Horizon::Week.start(today)? + Duration::weeks(1),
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
            } else {
                text.parse().ok()?
            }
        }
    };
    (1..=9999).contains(&date.year()).then_some(date)
}

// The visible page determines the group. Move to the original target index
// so a downward drag lands after the target and an upward one before it.
pub(crate) fn reordered(mut group: Vec<i64>, from: i64, to: i64) -> Option<Vec<i64>> {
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
