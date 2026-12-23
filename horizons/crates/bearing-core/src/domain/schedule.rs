use super::Item;
use chrono::{Datelike, Days, NaiveDate};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum Horizon {
    Today,
    Week,
    Month,
    Year,
    Lifetime,
    Inbox,
}

impl Horizon {
    pub const BOARD: [Self; 5] = [
        Self::Today,
        Self::Week,
        Self::Month,
        Self::Year,
        Self::Lifetime,
    ];

    pub const ALL: [Self; 6] = [
        Self::Today,
        Self::Week,
        Self::Month,
        Self::Year,
        Self::Lifetime,
        Self::Inbox,
    ];

    pub fn undated(self) -> bool {
        matches!(self, Self::Lifetime | Self::Inbox)
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Week => "This week",
            Self::Month => "This month",
            Self::Year => "This year",
            Self::Lifetime => "Lifetime",
            Self::Inbox => "Backlog",
        }
    }

    pub fn start(self, date: NaiveDate) -> Option<NaiveDate> {
        match self {
            Self::Today => Some(date),
            Self::Week => {
                date.checked_sub_days(Days::new(date.weekday().num_days_from_monday().into()))
            }
            Self::Month => date.with_day(1),
            Self::Year => date.with_ordinal(1),
            Self::Lifetime | Self::Inbox => None,
        }
    }

    pub fn subtitle(self, date: NaiveDate) -> String {
        match self {
            Self::Today => date.format("%a, %-d %b").to_string(),
            Self::Week => {
                let monday = self.start(date).unwrap();
                format!(
                    "{} – {}",
                    monday.format("%-d %b"),
                    (monday + Days::new(6)).format("%-d %b")
                )
            }
            Self::Month => date.format("%B %Y").to_string(),
            Self::Year => date.year().to_string(),
            Self::Lifetime => "Anytime".into(),
            Self::Inbox => "No date".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(usize)]
pub enum Repeat {
    #[default]
    Off,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl Repeat {
    pub const ALL: [Self; 5] = [
        Self::Off,
        Self::Daily,
        Self::Weekly,
        Self::Monthly,
        Self::Yearly,
    ];
    pub fn label(self) -> &'static str {
        ["Off", "Daily", "Weekly", "Monthly", "Yearly"][self as usize]
    }
    pub(crate) fn next(self, date: NaiveDate, anchor: u32) -> Option<NaiveDate> {
        let next = match self {
            Self::Off => return None,
            Self::Daily => date.succ_opt()?,
            Self::Weekly => date.checked_add_days(Days::new(7))?,
            Self::Monthly | Self::Yearly => {
                let d = date.checked_add_months(chrono::Months::new(if self == Self::Monthly {
                    1
                } else {
                    12
                }))?;
                let last = d
                    .with_day(1)?
                    .checked_add_months(chrono::Months::new(1))?
                    .pred_opt()?
                    .day();
                d.with_day(anchor.min(last))?
            }
        };
        (next.year() <= 9999).then_some(next)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Schedule {
    /// Calendar days after the planned start. Zero means a single day.
    pub extra_days: u32,
    pub block: Option<(u16, u16)>,
    pub repeat: Repeat,
    pub anchor: Option<u32>,
}

impl Schedule {
    /// Build a new plan. Item::edit restores the existing recurrence anchor
    /// when the day and cadence are unchanged.
    pub fn new(
        place: Placement,
        extra_days: u32,
        block: Option<(u16, u16)>,
        repeat: Repeat,
    ) -> Result<Self, &'static str> {
        let schedule = Self {
            extra_days,
            block,
            repeat,
            anchor: None,
        };
        schedule.validate_for(place)?;
        Ok(schedule)
    }

    pub(crate) fn valid_block(start: u16, end: u16) -> bool {
        start < end && end <= 1440
    }

    pub(crate) fn single_day(place: Placement, extra_days: u32) -> bool {
        place.lane == Horizon::Today && extra_days == 0
    }

    /// Validate the parsed plan before the editor or mutation adapter saves it.
    pub fn validate_for(self, place: Placement) -> Result<(), &'static str> {
        if !place.lane.undated() && !Placement::valid_date(place.date) {
            return Err("Choose a date between years 1 and 9999.");
        }
        if place.lane != Horizon::Today && self != Self::default() {
            return Err("Choose a day to set a time, end date or repeat rule.");
        }
        if (self.block.is_some() || self.repeat != Repeat::Off)
            && !Self::single_day(place, self.extra_days)
        {
            return Err("Remove the time and repeat rule before adding an end date.");
        }
        if self.extra_days > 0 && !self.valid_span(place.date) {
            return Err("Choose an earlier date.");
        }
        if let Some((start, end)) = self.block
            && !Self::valid_block(start, end)
        {
            return Err("Enter a start and a later end on the same day, e.g. 09:00 to 10:30.");
        }
        Ok(())
    }

    pub fn valid_span(self, start: NaiveDate) -> bool {
        self.repeat == Repeat::Off
            && self.block.is_none()
            && Placement::valid_date(start)
            && start
                .checked_add_days(Days::new(self.extra_days.into()))
                .is_some_and(Placement::valid_date)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Placement {
    pub lane: Horizon,
    pub date: NaiveDate,
}

impl Placement {
    pub(crate) fn valid_date(date: NaiveDate) -> bool {
        (1..=9999).contains(&date.year())
    }

    pub fn new(lane: Horizon, date: NaiveDate) -> Self {
        Self { lane, date }
    }
    pub fn period_start(self) -> Self {
        Self::new(self.lane, self.lane.start(self.date).unwrap_or(self.date))
    }
    // A continuation is visible here but still belongs to its original start for moves.
    pub fn shows(self, item: &Item) -> bool {
        if self.lane == Horizon::Today {
            item.scheduled_on(self.date)
        } else {
            self.matches(item)
        }
    }
    pub fn matches(self, item: &Item) -> bool {
        self.lane == item.lane && self.lane.start(self.date) == item.period
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Horizon::*;

    #[test]
    fn monday_and_leap_day() {
        let date = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        assert_eq!(Week.subtitle(date), "30 Dec – 5 Jan");
        assert_eq!(
            Month
                .start(NaiveDate::from_ymd_opt(2024, 2, 29).unwrap())
                .unwrap()
                .day(),
            1
        );
        assert_eq!(Lifetime.start(date), None);
    }

    #[test]
    fn monthly_repeat_returns_to_anchor_after_short_month() {
        let january = NaiveDate::from_ymd_opt(2024, 1, 31).unwrap();
        let february = Repeat::Monthly.next(january, 31).unwrap();
        assert_eq!(february, NaiveDate::from_ymd_opt(2024, 2, 29).unwrap());
        assert_eq!(
            Repeat::Monthly.next(february, 31),
            NaiveDate::from_ymd_opt(2024, 3, 31)
        );
    }

    #[test]
    fn repeats_stop_at_four_digit_year_limit() {
        let last = NaiveDate::from_ymd_opt(9999, 12, 31).unwrap();
        for repeat in Repeat::ALL {
            assert_eq!(repeat.next(last, 31), None);
        }
    }
}
