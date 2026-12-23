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

    /// Open work that is not on the plan: no date, or a day that has passed.
    /// A current or future day keeps a task out even if its deadline passed.
    /// Board cards and goals only count once a deadline has been missed.
    pub fn in_backlog(&self, today: NaiveDate) -> bool {
        if self.done {
            return false;
        }
        let missed = self.deadline.is_some_and(|d| d < today);
        match self.lane {
            Horizon::Inbox => self.project.is_none() || missed,
            Horizon::Today => self.day_range().is_some_and(|(_, end)| end < today),
            Horizon::Week | Horizon::Month | Horizon::Year => {
                missed && self.period < self.lane.start(today)
            }
            Horizon::Lifetime => missed,
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn item(lane: Horizon, period: Option<NaiveDate>) -> Item {
        Item {
            priority: false,
            notes: String::new(),
            tags: String::new(),
            id: 1,
            title: "Task".into(),
            lane,
            done: false,
            completed_on: None,
            period,
            parent: None,
            progress: (0, 0),
            schedule: Schedule::default(),
            project: None,
            column: None,
            deadline: None,
        }
    }

    #[test]
    fn backlog_holds_only_work_without_a_current_plan() {
        let today: NaiveDate = "2026-12-23".parse().unwrap();
        let past: NaiveDate = "2026-12-14".parse().unwrap();
        let next: NaiveDate = "2026-12-24".parse().unwrap();

        let mut undated = item(Horizon::Inbox, None);
        assert!(undated.in_backlog(today));
        undated.project = Some(1);
        assert!(!undated.in_backlog(today));
        undated.deadline = Some(past);
        assert!(undated.in_backlog(today));
        undated.done = true;
        assert!(!undated.in_backlog(today));

        let mut day = item(Horizon::Today, Some(past));
        assert!(day.in_backlog(today));
        day.schedule.extra_days = 9;
        assert!(!day.in_backlog(today), "a span that includes today");
        day = item(Horizon::Today, Some(next));
        day.deadline = Some(past);
        assert!(!day.in_backlog(today) && day.overdue(today));

        let mut goal = item(Horizon::Week, Horizon::Week.start(past));
        assert!(!goal.in_backlog(today), "past goals stay in Review earlier");
        goal.deadline = Some(past);
        assert!(goal.in_backlog(today));
        goal.period = Horizon::Week.start(today);
        assert!(!goal.in_backlog(today));

        let mut lifetime = item(Horizon::Lifetime, None);
        assert!(!lifetime.in_backlog(today));
        lifetime.deadline = Some(past);
        assert!(lifetime.in_backlog(today));
    }
}
