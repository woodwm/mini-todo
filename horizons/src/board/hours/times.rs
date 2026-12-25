//! Reading and writing times of day, in minutes from midnight.
use crate::domain::{Repeat, Schedule};

pub(in crate::board) fn clock(minutes: u16) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}
pub(in crate::board) fn range((a, b): (u16, u16)) -> String {
    format!("{}-{}", clock(a), clock(b))
}
pub(in crate::board) fn summary(schedule: Schedule) -> String {
    let mut labels = vec![];
    if let Some(block) = schedule.block {
        labels.push(range(block))
    }
    if schedule.repeat != Repeat::Off {
        labels.push(format!("↻ {}", schedule.repeat.label()))
    }
    labels.join("  ")
}

pub(in crate::board) fn parse_clock(s: &str) -> Result<u16, ()> {
    let (h, m) = s.trim().split_once(':').ok_or(())?;
    if m.len() != 2 || h.len() > 2 {
        return Err(());
    }
    let h = h.parse::<u16>().map_err(|_| ())?;
    let m = m.parse::<u16>().map_err(|_| ())?;
    if h > 24 || m > 59 || h == 24 && m != 0 {
        return Err(());
    }
    Ok(h * 60 + m)
}
pub(in crate::board) fn parse_range(text: &str) -> Result<Option<(u16, u16)>, ()> {
    if text.is_empty() {
        return Ok(None);
    }
    let (a, b) = text.split_once(['-', '–']).ok_or(())?;
    let (a, b) = (parse_clock(a)?, parse_clock(b)?);
    if a >= b {
        return Err(());
    }
    Ok(Some((a, b)))
}

#[core::prelude::v1::test]
fn ranges_parse_only_valid_times() {
    assert_eq!(parse_range("23:15–24:00"), Ok(Some((1395, 1440))));
    for bad in ["12:60-13:00", "9:30-8:00", "10:00-10:00", "23:15-24:01"] {
        assert!(parse_range(bad).is_err())
    }
}
