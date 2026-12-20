use super::{
    ApiHorizon, DateRange, PlanningSnapshot, ProjectId, Result, ServiceError, TaskId, TimeBlock,
    agenda::overlap_start,
};
use crate::domain::{Horizon, Item};
use chrono::{Datelike, Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Copy, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextScope {
    #[default]
    Today,
    Week,
    Month,
    Year,
    Project(ProjectId),
}

#[derive(Debug, Copy, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ContextBudget {
    pub max_tasks: usize,
    /// Combined task titles, measured in Unicode scalar values.
    pub max_text_chars: usize,
}

impl Default for ContextBudget {
    fn default() -> Self {
        Self {
            max_tasks: 25,
            max_text_chars: 2_000,
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ContextRequest {
    pub scope: ContextScope,
    pub budget: ContextBudget,
}

#[derive(Debug, Serialize)]
pub struct PlanningContext {
    pub reference_date: NaiveDate,
    pub timezone: String,
    pub completed_count: usize,
    pub scope: ContextScope,
    pub total: usize,
    pub truncated: bool,
    pub tasks: BTreeMap<TaskId, ContextTask>,
    pub priorities: ContextGroup,
    pub overdue: ContextGroup,
    pub deadlines: ContextGroup,
    pub scheduled: ContextGroup,
    pub goals: ContextGroup,
    pub inbox: ContextGroup,
}

#[derive(Debug, Serialize, Default)]
pub struct ContextGroup {
    pub total: usize,
    pub ids: Vec<TaskId>,
}

#[derive(Debug, Serialize)]
pub struct ContextTask {
    pub title: String,
    pub horizon: ApiHorizon,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<TaskId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period_start: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled_start: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled_end: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block: Option<TimeBlock>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deadline: Option<NaiveDate>,
}

impl ContextScope {
    fn range(self, day: NaiveDate) -> Result<Option<DateRange>> {
        let (start, end) = match self {
            Self::Project(_) => return Ok(None),
            Self::Today => (day, day),
            Self::Week => {
                let monday = Horizon::Week
                    .start(day)
                    .ok_or(ServiceError::InvalidDateRange)?;
                (
                    monday,
                    monday
                        .checked_add_days(Days::new(6))
                        .ok_or(ServiceError::InvalidDateRange)?,
                )
            }
            Self::Month => {
                let start = day.with_day(1).ok_or(ServiceError::InvalidDateRange)?;
                let end = start
                    .checked_add_months(Months::new(1))
                    .and_then(|d| d.pred_opt())
                    .ok_or(ServiceError::InvalidDateRange)?;
                (start, end)
            }
            Self::Year => (
                day.with_ordinal(1).ok_or(ServiceError::InvalidDateRange)?,
                NaiveDate::from_ymd_opt(day.year(), 12, 31)
                    .ok_or(ServiceError::InvalidDateRange)?,
            ),
        };
        Ok(Some(DateRange { start, end }))
    }
}

struct Groups {
    overdue: bool,
    deadlines: bool,
    scheduled: bool,
    goals: bool,
    inbox: bool,
}

impl Groups {
    fn for_task(item: &Item, range: Option<DateRange>, today: NaiveDate) -> Self {
        Self {
            overdue: item.overdue(today),
            deadlines: item
                .deadline
                .is_some_and(|d| range.is_none_or(|r| r.contains(d))),
            scheduled: range.map_or_else(
                || item.day_range().is_some(),
                |r| overlap_start(item, r).is_some(),
            ),
            goals: matches!(
                item.lane,
                Horizon::Week | Horizon::Month | Horizon::Year | Horizon::Lifetime
            ) && range.is_none_or(|r| {
                item.period.is_some_and(|p| {
                    item.lane
                        .start(r.start)
                        .is_some_and(|first| first <= p && p <= r.end)
                })
            }),
            inbox: item.lane == Horizon::Inbox,
        }
    }
}

impl PlanningSnapshot {
    /// The calendar scopes include current goals, open Inbox and overdue work.
    /// Project scope instead selects all open tasks on that board.
    pub fn context(&self, request: ContextRequest) -> Result<PlanningContext> {
        let ContextRequest { scope, budget } = request;
        if !(1..=200).contains(&budget.max_tasks) || !(1..=20_000).contains(&budget.max_text_chars)
        {
            return Err(ServiceError::InvalidBudget);
        }
        if let ContextScope::Project(id) = scope {
            if id.0 <= 0 {
                return Err(ServiceError::InvalidId);
            }
            if !self.projects.iter().any(|p| p.id == id.0) {
                return Err(ServiceError::ProjectNotFound(id));
            }
        }
        let today = self.query.reference_date;
        let range = scope.range(today)?;
        let mut rows = Vec::new();
        let mut completed_count = 0;
        for item in &self.items {
            if let ContextScope::Project(id) = scope
                && item.project != Some(id.0)
            {
                continue;
            }
            if item.done {
                if range.is_none_or(|r| item.completed_on.is_some_and(|d| r.contains(d))) {
                    completed_count += 1;
                }
                continue;
            }
            let groups = Groups::for_task(item, range, today);
            if groups.overdue
                || groups.deadlines
                || groups.scheduled
                || groups.goals
                || groups.inbox
            {
                rows.push((item, groups));
            }
        }
        rows.sort_by_key(|(i, g)| {
            (
                !g.overdue,
                !i.priority,
                !g.deadlines,
                !g.scheduled,
                !g.goals,
            )
        });
        let mut result = PlanningContext {
            completed_count,
            reference_date: today,
            timezone: self.query.timezone.clone(),
            scope,
            total: rows.len(),
            truncated: false,
            tasks: BTreeMap::new(),
            priorities: ContextGroup::default(),
            overdue: ContextGroup::default(),
            deadlines: ContextGroup::default(),
            scheduled: ContextGroup::default(),
            goals: ContextGroup::default(),
            inbox: ContextGroup::default(),
        };
        let mut remaining = budget.max_text_chars;
        for (item, groups) in rows {
            let id = TaskId(item.id);
            let included = remaining > 0 && result.tasks.len() < budget.max_tasks;
            for (member, group) in [
                (item.priority, &mut result.priorities),
                (groups.overdue, &mut result.overdue),
                (groups.deadlines, &mut result.deadlines),
                (groups.scheduled, &mut result.scheduled),
                (groups.goals, &mut result.goals),
                (groups.inbox, &mut result.inbox),
            ] {
                if member {
                    group.total += 1;
                    if included {
                        group.ids.push(id);
                    }
                }
            }
            if !included {
                result.truncated = true;
                continue;
            }
            let title: String = item.title.chars().take(remaining).collect();
            remaining -= title.chars().count();
            result.truncated |= title.len() < item.title.len();
            let span = item.day_range();
            result.tasks.insert(
                id,
                ContextTask {
                    title,
                    horizon: item.lane.into(),
                    project_id: item.project.map(ProjectId),
                    parent_id: item.parent.map(TaskId),
                    period_start: item.period.filter(|_| item.lane != Horizon::Today),
                    scheduled_start: span.map(|(start, _)| start),
                    scheduled_end: span.and_then(|(start, end)| (start != end).then_some(end)),
                    block: item
                        .schedule
                        .block
                        .map(|(start_minute, end_minute)| TimeBlock {
                            start_minute,
                            end_minute,
                        }),
                    deadline: item.deadline,
                },
            );
        }
        Ok(result)
    }
}
