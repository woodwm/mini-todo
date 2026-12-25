//! The rules for what a task row says on each page. `task_row` only draws them.

use super::subtask_progress;
use crate::board::{Page, agenda, backlog, hours, planning};
use crate::domain::{Horizon, Item, Schedule};
use chrono::NaiveDate;

#[cfg(test)]
mod tests;

#[derive(Debug, PartialEq)]
pub(super) struct RowContent<'a> {
    /// Set when the title shares its line with the board and why the task waits.
    pub waiting: Option<Waiting<'a>>,
    pub deadline: Option<DeadlineLine>,
    pub schedule: Option<ScheduleLine>,
    /// When the task is filed, if the page does not already say so.
    pub period: Option<String>,
    /// The board name on a line of its own.
    pub project: Option<&'a str>,
    /// The goal to link to.
    pub parent: Option<i64>,
    pub subtasks: Option<Subtasks>,
    /// The page has an order set by hand, so the row leaves room for a handle.
    pub gutter: bool,
    /// Whether other tasks can be dropped on the row to reorder them.
    pub sortable: bool,
    /// Whether the row has a handle to drag it by.
    pub handle: bool,
    pub flush_right: bool,
}

#[derive(Debug, PartialEq)]
pub(super) struct Waiting<'a> {
    pub project: Option<&'a str>,
    /// The text, and whether it reports a missed deadline.
    pub since: Option<(String, bool)>,
}

#[derive(Debug, PartialEq)]
pub(super) struct DeadlineLine {
    pub text: String,
    /// The deadline is today or has passed.
    pub urgent: bool,
    pub truncate: bool,
}

#[derive(Debug, PartialEq)]
pub(super) struct ScheduleLine {
    pub text: String,
    pub emphasized: bool,
}

#[derive(Debug, PartialEq)]
pub(super) struct Subtasks {
    /// The completed share, on rows that draw a progress bar beside the count.
    pub bar: Option<f32>,
    pub label: String,
}

/// `board_name` names the item's board, and `panel_open` says whether a popover
/// is open over the page.
pub(super) fn row_content<'a>(
    item: &Item,
    page: Page,
    today: NaiveDate,
    board_name: Option<&'a str>,
    panel_open: bool,
) -> RowContent<'a> {
    let focus_list = page == Page::Inbox;
    let on_board = matches!(page, Page::Project(_));
    let waiting = focus_list && !item.done;
    let project = board_name.filter(|name| !on_board && !name.is_empty());
    // Agenda files a task under its next date. When that is the deadline, the
    // deadline line need not repeat it and takes the board name instead.
    let grouped_deadline =
        page == Page::Agenda && item.deadline.is_some() && item.deadline == agenda::next_date(item);
    let gutter = matches!(
        page,
        Page::Agenda | Page::Inbox | Page::Project(_) | Page::Horizons
    );
    let sortable = gutter && !item.done;
    // These rows are placed by date or time rather than by hand.
    let placed = (focus_list && item.overdue(today))
        || (page == Page::Horizons && item.schedule.block.is_some());

    RowContent {
        waiting: waiting.then(|| {
            let (text, missed) = backlog::waiting_since(item, today);
            Waiting {
                project,
                since: (!text.is_empty()).then_some((text, missed)),
            }
        }),
        deadline: item.deadline.filter(|_| !waiting).map(|day| DeadlineLine {
            text: if grouped_deadline {
                project.map_or_else(
                    || "Deadline".to_string(),
                    |name| format!("Deadline  ·  {name}"),
                )
            } else {
                format!("Due: {}", planning::day_label(day, today))
            },
            urgent: day <= today,
            truncate: grouped_deadline,
        }),
        schedule: (!waiting && item.schedule != Schedule::default()).then(|| ScheduleLine {
            text: if item.schedule.extra_days > 0 {
                planning::item_when(item, today)
            } else {
                hours::summary(item.schedule)
            },
            emphasized: !matches!(page, Page::Week | Page::Horizons | Page::CalendarGrid),
        }),
        period: (!waiting && shows_period(item, page, today, panel_open))
            .then(|| planning::when_label(item.lane, item.period, today)),
        project: project.filter(|_| !grouped_deadline && !waiting),
        parent: item.parent.filter(|_| focus_list && !waiting),
        subtasks: subtasks(item, page),
        gutter,
        sortable,
        handle: sortable && !placed,
        flush_right: page == Page::Horizons,
    }
}

fn shows_period(item: &Item, page: Page, today: NaiveDate, panel_open: bool) -> bool {
    // A span gives its dates on the schedule line. The calendar page needs no
    // label either, except in a popover.
    if item.schedule.extra_days != 0 || (page == Page::CalendarGrid && !panel_open) {
        return false;
    }
    // Agenda has already filed these under their day.
    let agenda_day = page == Page::Agenda
        && item.lane == Horizon::Today
        && item
            .deadline
            .is_none_or(|deadline| item.period <= Some(deadline));
    let outside_current_period = page != Page::Horizons
        && !page.is_planner()
        && item.period != item.lane.start(today)
        && !agenda_day;
    let dated_card = matches!(page, Page::Project(_)) && item.period.is_some();
    outside_current_period || dated_card
}

fn subtasks(item: &Item, page: Page) -> Option<Subtasks> {
    let (done, total) = item.progress;
    let count_only = page == Page::Inbox || matches!(page, Page::Project(_));
    let bar = !count_only
        && !matches!(
            (page, item.lane),
            (Page::Horizons, _)
                | (Page::Week, Horizon::Week)
                | (Page::Month, Horizon::Month | Horizon::Week)
                | (Page::Year, Horizon::Year | Horizon::Month)
        );
    (total > 0).then(|| Subtasks {
        bar: bar.then_some(done as f32 / total as f32),
        label: if count_only {
            subtask_progress(done, total)
        } else {
            format!("{done} of {total}")
        },
    })
}
