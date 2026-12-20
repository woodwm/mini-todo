use super::{Change, Horizon, Placement, Schedule};
use chrono::NaiveDate;

#[derive(Debug)]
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
