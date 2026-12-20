use super::{Change, Horizon, Placement, Schedule};
use chrono::NaiveDate;

#[derive(Debug, PartialEq, Eq)]
pub struct Item {
    pub priority: bool,
    pub notes: String,
    pub tags: String,
    pub id: i64,
    pub title: String,
    pub lane: Horizon,
    pub done: bool,
    pub completed_on: Option<NaiveDate>,
    pub period: Option<NaiveDate>,
    pub parent: Option<i64>,
    pub progress: (usize, usize),
    pub schedule: Schedule,
    pub project: Option<i64>,
    pub column: Option<i64>,
    pub deadline: Option<NaiveDate>,
}

impl Item {
    pub fn day_range(&self) -> Option<(NaiveDate, NaiveDate)> {
        if self.lane != Horizon::Today {
            return None;
        }
        let start = self.period?;
        Some((
            start,
            start.checked_add_days(chrono::Days::new(self.schedule.extra_days.into()))?,
        ))
    }

    pub fn scheduled_on(&self, date: NaiveDate) -> bool {
        self.day_range()
            .is_some_and(|(a, b)| a <= date && date <= b)
    }

    pub fn overdue(&self, today: NaiveDate) -> bool {
        !self.done
            && (self.deadline.is_some_and(|d| d < today)
                || self.day_range().is_some_and(|(_, end)| end < today))
    }

    // Moving a recurring task to a different day starts a new monthly anchor.
    // Undo uses the previous schedule verbatim, including its original anchor.
    pub fn edit(&self, title: String, place: Placement, mut schedule: Schedule) -> Change {
        schedule.anchor =
            if self.period == Some(place.date) && self.schedule.repeat == schedule.repeat {
                self.schedule.anchor
            } else {
                None
            };
        Change::Edit(self.id, title, place, schedule)
    }

    pub fn move_to(&self, place: Placement) -> Change {
        self.edit(self.title.clone(), place, self.schedule)
    }

    pub fn placement(&self, fallback: NaiveDate) -> Placement {
        Placement::new(self.lane, self.period.unwrap_or(fallback))
    }
}
