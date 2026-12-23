use super::{DateRange, PlanningSnapshot, Progress, Result, TaskSummary};
use crate::domain::{Horizon, Item};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

// A deadline can bring an otherwise unscheduled task into view without
// changing its placement. A task with both dates appears only once.
pub fn next_date(item: &Item) -> Option<NaiveDate> {
    let scheduled = item.period.filter(|_| item.lane == Horizon::Today);
    scheduled.into_iter().chain(item.deadline).min()
}
/// Desktop Agenda lists open tasks by their earliest future date. A range
/// query can still find a later deadline or the continuation of an active span.
pub fn upcoming_date(item: &Item, today: NaiveDate) -> Option<NaiveDate> {
    next_date(item).filter(|date| !item.done && *date > today)
}

pub fn due(item: &Item, day: NaiveDate) -> bool {
    next_date(item).is_some_and(|date| date <= day)
}

pub fn counts_today(item: &Item, day: NaiveDate) -> bool {
    if !item.done {
        return due(item, day);
    }
    match item.completed_on {
        Some(date) => date == day && due(item, day),
        None => next_date(item) == Some(day),
    }
}

#[derive(Default, Debug, Copy, Clone, PartialEq, Eq)]
pub struct Workload {
    pub progress: Progress,
    pub scheduled_minutes: u64,
}

impl Workload {
    fn record(&mut self, item: &Item, day: NaiveDate) {
        self.progress.record(item.done);
        if !item.done
            && item.scheduled_on(day)
            && let Some((start, end)) = item.schedule.block
        {
            self.scheduled_minutes += u64::from(end.saturating_sub(start));
        }
    }
}

/// Desktop progress for what is planned on a day. Unlike `today_workload`,
/// slipped work waits in Backlog and is only counted once it is finished.
pub fn plan_workload(items: &[Item], day: NaiveDate) -> Workload {
    let mut workload = Workload::default();
    for item in items.iter().filter(|item| {
        if item.done {
            counts_today(item, day)
        } else {
            item.scheduled_on(day) || item.deadline == Some(day)
        }
    }) {
        workload.record(item, day);
    }
    workload
}

/// Use the rows visible to this caller, preserving desktop and agent policies.
pub fn today_workload(items: &[Item], day: NaiveDate) -> Workload {
    let mut workload = Workload::default();
    for item in items.iter().filter(|item| counts_today(item, day)) {
        workload.record(item, day);
    }
    workload
}

pub fn section(i: &Item, today: NaiveDate) -> usize {
    if i.overdue(today) {
        0
    } else if i.priority {
        1
    } else if i.schedule.block.is_some() {
        2
    } else {
        3
    }
}

#[derive(Debug, Serialize)]
pub struct TodayOverview {
    pub date: NaiveDate,
    pub planned_count: usize,
    pub completed_count: usize,
    pub scheduled_minutes: u64,
    pub overdue: Vec<TaskSummary>,
    pub priority: Vec<TaskSummary>,
    pub timed: Vec<TaskSummary>,
    pub other: Vec<TaskSummary>,
    pub completed: Vec<TaskSummary>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgendaRequest {
    pub range: DateRange,
    #[serde(default)]
    pub include_completed: bool,
    /// Include outstanding tasks overdue on the reference day even outside the range.
    #[serde(default)]
    pub include_overdue: bool,
}

#[derive(Debug, Serialize)]
pub struct Agenda {
    pub range: DateRange,
    pub entries: Vec<AgendaEntry>,
}

#[derive(Debug, Serialize)]
pub struct AgendaEntry {
    pub task: TaskSummary,
    pub scheduled_in_range: bool,
    pub deadline_in_range: bool,
    pub overdue: bool,
}

pub(super) fn overlap_start(item: &Item, range: DateRange) -> Option<NaiveDate> {
    let (start, end) = item.day_range()?;
    (start <= range.end && end >= range.start).then_some(start.max(range.start))
}

impl PlanningSnapshot {
    /// Follow the desktop's section ordering and completion accounting.
    pub fn today(&self) -> Result<TodayOverview> {
        let date = self.query.reference_date;
        let mut overview = TodayOverview {
            date,
            planned_count: 0,
            completed_count: 0,
            scheduled_minutes: 0,
            overdue: vec![],
            priority: vec![],
            timed: vec![],
            other: vec![],
            completed: vec![],
        };
        let mut open = Vec::new();
        let mut workload = Workload::default();
        for item in self.items.iter().filter(|i| counts_today(i, date)) {
            workload.record(item, date);
            if item.done {
                overview.completed.push(item.into());
                continue;
            }
            open.push(item);
        }
        overview.planned_count = workload.progress.total;
        overview.completed_count = workload.progress.completed;
        overview.scheduled_minutes = workload.scheduled_minutes;
        open.sort_by_key(|i| i.schedule.block.map_or(u16::MAX, |b| b.0));
        for item in open {
            let group = match section(item, date) {
                0 => &mut overview.overdue,
                1 => &mut overview.priority,
                2 => &mut overview.timed,
                _ => &mut overview.other,
            };
            group.push(item.into());
        }
        Ok(overview)
    }

    /// One entry per task. A span intersects the range even when it started earlier.
    pub fn agenda(&self, request: AgendaRequest) -> Result<Agenda> {
        let range = request.range;
        range.validate()?;
        let mut rows = vec![];
        for item in &self.items {
            if item.done && !request.include_completed {
                continue;
            }
            let scheduled = overlap_start(item, range);
            let deadline = item.deadline.filter(|d| range.contains(*d));
            let overdue = item.overdue(self.query.reference_date);
            let date = scheduled.into_iter().chain(deadline).min();
            if date.is_none() && !(overdue && request.include_overdue) {
                continue;
            }
            rows.push((
                (date, item.schedule.block.map_or(u16::MAX, |b| b.0)),
                AgendaEntry {
                    task: item.into(),
                    scheduled_in_range: scheduled.is_some(),
                    deadline_in_range: deadline.is_some(),
                    overdue,
                },
            ));
        }
        rows.sort_by_key(|(key, _)| *key);
        Ok(Agenda {
            range,
            entries: rows.into_iter().map(|(_, entry)| entry).collect(),
        })
    }
}
