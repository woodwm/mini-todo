//! What the saved planner says about a day or a longer period. The caller gives
//! the dates, so none of this depends on the page or the clock.
use super::Planner;
use crate::domain::{Horizon, Item, Placement, Project};
use chrono::{Datelike, Days, Months, NaiveDate};

impl Planner {
    /// The boards in use. Archived boards and templates are left out.
    pub(in crate::board) fn open_boards(&self) -> impl Iterator<Item = &Project> {
        self.projects
            .iter()
            .filter(|p| !p.archived && p.template.is_none())
    }

    pub(in crate::board) fn backlog_count(&self, today: NaiveDate) -> usize {
        self.items.iter().filter(|i| i.in_backlog(today)).count()
    }

    /// Positions of the overdue and the undated tasks, in display order.
    pub(in crate::board) fn backlog(&self, today: NaiveDate) -> (Vec<usize>, Vec<usize>) {
        let (mut overdue, mut undated): (Vec<_>, Vec<_>) = (0..self.items.len())
            .filter(|&i| self.items[i].in_backlog(today))
            .partition(|&i| self.items[i].overdue(today));
        undated.reverse();
        // Missed deadlines lead, oldest first; then the most recently slipped.
        overdue.sort_by_key(|&i| {
            let item = &self.items[i];
            match item.deadline.filter(|day| *day < today) {
                Some(day) => (0, day.num_days_from_ce()),
                None => (
                    1,
                    -item
                        .day_range()
                        .map_or(0, |(_, end)| end.num_days_from_ce()),
                ),
            }
        });
        (overdue, undated)
    }

    /// Positions of the completed tasks that had no date, newest first.
    pub(in crate::board) fn done_without_date(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.items.len()).rev().filter(|&i| {
            let item = &self.items[i];
            item.lane == Horizon::Inbox && item.done
        })
    }

    /// The tasks of a Horizons column, in the order drawn.
    pub(in crate::board) fn column(&self, place: Placement) -> Vec<&Item> {
        let mut items: Vec<_> = self.items.iter().filter(|i| place.shows(i)).collect();
        if place.lane == Horizon::Today {
            // Timed tasks follow the clock. The stable sort leaves the rest as dragged.
            items.sort_by_key(|i| (i.schedule.block.is_none(), i.schedule.block));
        }
        items
    }

    /// How many tasks from past periods a column offers to review. Only the
    /// current period does.
    pub(in crate::board) fn earlier_waiting(&self, shown: Placement, today: NaiveDate) -> usize {
        let lane = shown.lane;
        if lane == Horizon::Today || lane.start(shown.date) != lane.start(today) {
            return 0;
        }
        self.items
            .iter()
            .filter(|i| i.lane == lane && !i.done && i.period < lane.start(today))
            .count()
    }

    /// A day's tasks, open ones first.
    pub(in crate::board) fn day_list(&self, day: NaiveDate) -> Vec<&Item> {
        let place = Placement::new(Horizon::Today, day);
        let mut tasks: Vec<_> = self.items.iter().filter(|i| place.shows(i)).collect();
        // Preserve manual order within each group. A deadline alone is not a placement.
        tasks.sort_by_key(|item| item.done);
        tasks
    }

    /// The tasks of several days that touch a week, in the order drawn.
    pub(in crate::board) fn week_bars(
        &self,
        monday: NaiveDate,
    ) -> Vec<(NaiveDate, NaiveDate, &Item)> {
        let sunday = monday + Days::new(6);
        let mut spans: Vec<_> = self
            .items
            .iter()
            .filter_map(|i| {
                let (a, b) = i.day_range()?;
                (a < b && a <= sunday && b >= monday).then_some((a, b, i))
            })
            .collect();
        spans.sort_by_key(|(a, b, _)| (*a, *b));
        spans
    }

    /// The Year page's tasks, in the order drawn: its goals, then each month's.
    pub(in crate::board) fn year_ids(&self, date: NaiveDate) -> Vec<i64> {
        let year = Placement::new(Horizon::Year, date);
        let months = year_months(date).map(|first| Placement::new(Horizon::Month, first));
        std::iter::once(year)
            .chain(months)
            .flat_map(|place| self.items.iter().filter(move |i| place.matches(i)))
            .map(|i| i.id)
            .collect()
    }
}

/// The first day of each month in the date's year.
pub(in crate::board) fn year_months(date: NaiveDate) -> [NaiveDate; 12] {
    let first = Horizon::Year.start(date).unwrap();
    std::array::from_fn(|i| first + Months::new(i as u32))
}

#[cfg(test)]
mod tests;
