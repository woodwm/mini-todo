use super::*;
use crate::domain::{Item, Repeat};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Direct children in board order. Callers provide their own visible rows.
pub fn children(items: &[Item], parent: TaskId) -> impl Iterator<Item = &Item> + Clone {
    items
        .iter()
        .filter(move |item| item.parent == Some(parent.0))
}

/// Ties retain board order. Dates sort earliest first with missing dates last.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskSort {
    #[default]
    Board,
    Title,
    Deadline,
    Scheduled,
    Priority,
    Completed,
}

/// All specified filters are combined. The default includes open and completed tasks.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TaskFilter {
    pub completed: Option<bool>,
    pub priority: Option<bool>,
    pub overdue: Option<bool>,
    pub project_id: Option<ProjectId>,
    /// Only immediate children of this task.
    pub parent_id: Option<TaskId>,
    pub horizon: Option<ApiHorizon>,
    /// Require every stored tag, case insensitive. An initial # is optional.
    pub tags: Vec<String>,
    /// Filter by the start of a planning period, including day placements.
    pub period: Option<DateRange>,
    pub completed_on: Option<DateRange>,
    pub sort: TaskSort,
    /// Inclusive overlap with a day schedule, independent of the deadline.
    pub scheduled: Option<DateRange>,
    pub deadline: Option<DateRange>,
    pub page: PageRequest,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchRequest {
    pub query: String,
    /// Include notes in matching only. Summaries never contain note text.
    #[serde(default)]
    pub include_notes: bool,
    #[serde(default)]
    pub page: PageRequest,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GetTaskRequest {
    pub id: TaskId,
    #[serde(default)]
    pub include_notes: bool,
}

#[derive(Debug, Serialize)]
pub struct TaskSummary {
    pub id: TaskId,
    pub title: String,
    pub completed: bool,
    pub priority: bool,
    pub horizon: ApiHorizon,
    /// The day or start of the planning period. Absent for Inbox and Lifetime.
    pub period_start: Option<NaiveDate>,
    pub scheduled_start: Option<NaiveDate>,
    pub scheduled_end: Option<NaiveDate>,
    pub block: Option<TimeBlock>,
    pub deadline: Option<NaiveDate>,
    pub project_id: Option<ProjectId>,
    pub column_id: Option<ColumnId>,
    pub parent_id: Option<TaskId>,
    pub tags: Vec<String>,
    pub progress: Progress,
}

fn tags(item: &Item) -> impl Iterator<Item = &str> {
    item.tags
        .split(',')
        .map(|s| s.trim().trim_start_matches('#'))
        .filter(|s| !s.is_empty())
}

impl From<&Item> for TaskSummary {
    fn from(item: &Item) -> Self {
        let (scheduled_start, scheduled_end) = item.day_range().unzip();
        Self {
            id: TaskId(item.id),
            title: item.title.clone(),
            completed: item.done,
            priority: item.priority,
            horizon: item.lane.into(),
            period_start: item.period,
            scheduled_start,
            scheduled_end,
            block: item
                .schedule
                .block
                .map(|(start_minute, end_minute)| TimeBlock {
                    start_minute,
                    end_minute,
                }),
            deadline: item.deadline,
            project_id: item.project.map(ProjectId),
            column_id: item.column.map(ColumnId),
            parent_id: item.parent.map(TaskId),
            tags: tags(item).map(str::to_owned).collect(),
            progress: Progress {
                completed: item.progress.0,
                total: item.progress.1,
            },
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RepeatRule {
    Off,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl From<Repeat> for RepeatRule {
    fn from(repeat: Repeat) -> Self {
        match repeat {
            Repeat::Off => Self::Off,
            Repeat::Daily => Self::Daily,
            Repeat::Weekly => Self::Weekly,
            Repeat::Monthly => Self::Monthly,
            Repeat::Yearly => Self::Yearly,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct TimeBlock {
    #[serde(rename = "start", serialize_with = "time_of_day")]
    pub start_minute: u16,
    #[serde(rename = "end", serialize_with = "time_of_day")]
    pub end_minute: u16,
}

// Preserve the exclusive end-of-day boundary as 24:00.
fn time_of_day<S: serde::Serializer>(
    minutes: &u16,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.collect_str(&format_args!("{:02}:{:02}", minutes / 60, minutes % 60))
}

#[derive(Debug, Serialize)]
pub struct TaskDetail {
    pub task: TaskSummary,
    pub completed_on: Option<NaiveDate>,
    pub child_ids: Vec<TaskId>,
    pub repeat: RepeatRule,
    pub anchor: Option<u32>,
    pub parent_title: Option<String>,
    pub project_name: Option<String>,
    pub column_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

impl PlanningSnapshot {
    /// Sort the entire result before pagination.
    pub fn list_tasks(&self, filter: TaskFilter) -> Result<Page<TaskSummary>> {
        filter.page.validate()?;
        if filter.parent_id.is_some_and(|id| id.0 <= 0)
            || filter.project_id.is_some_and(|id| id.0 <= 0)
        {
            return Err(ServiceError::InvalidId);
        }
        for range in [
            filter.scheduled,
            filter.deadline,
            filter.period,
            filter.completed_on,
        ]
        .into_iter()
        .flatten()
        {
            range.validate()?;
        }
        let required: Vec<_> = filter
            .tags
            .iter()
            .map(|s| s.trim().trim_start_matches('#').to_lowercase())
            .collect();
        if required
            .iter()
            .any(|s| s.trim().is_empty() || s.contains(','))
        {
            return Err(ServiceError::InvalidFilter);
        }
        let mut matches: Vec<_> = self
            .items
            .iter()
            .filter(|i| {
                filter.completed.is_none_or(|done| i.done == done)
                    && filter
                        .priority
                        .is_none_or(|priority| i.priority == priority)
                    && filter
                        .overdue
                        .is_none_or(|overdue| i.overdue(self.query.reference_date) == overdue)
                    && filter.project_id.is_none_or(|id| i.project == Some(id.0))
                    && filter.parent_id.is_none_or(|id| i.parent == Some(id.0))
                    && filter.horizon.is_none_or(|h| ApiHorizon::from(i.lane) == h)
                    && filter.scheduled.is_none_or(|r| {
                        i.day_range()
                            .is_some_and(|(a, b)| a <= r.end && b >= r.start)
                    })
                    && filter
                        .deadline
                        .is_none_or(|r| i.deadline.is_some_and(|d| r.contains(d)))
                    && filter
                        .period
                        .is_none_or(|r| i.period.is_some_and(|d| r.contains(d)))
                    && filter
                        .completed_on
                        .is_none_or(|r| i.completed_on.is_some_and(|d| r.contains(d)))
                    && required
                        .iter()
                        .all(|wanted| tags(i).any(|t| t.to_lowercase() == *wanted))
            })
            .collect();
        let date_key = |date: Option<NaiveDate>| (date.is_none(), date);
        match filter.sort {
            TaskSort::Board => (),
            TaskSort::Title => matches.sort_by_cached_key(|i| i.title.to_lowercase()),
            TaskSort::Deadline => matches.sort_by_key(|i| date_key(i.deadline)),
            TaskSort::Scheduled => matches.sort_by_key(|i| date_key(i.day_range().map(|r| r.0))),
            TaskSort::Priority => matches.sort_by_key(|i| !i.priority),
            TaskSort::Completed => matches.sort_by_key(|i| date_key(i.completed_on)),
        }
        Ok(Page::new(matches, filter.page)?.map(TaskSummary::from))
    }

    /// Use the desktop search syntax and stable open-first ordering.
    pub fn search_tasks(&self, request: SearchRequest) -> Result<Page<TaskSummary>> {
        request.page.validate()?;
        if request.include_notes && !self.policy.allow_task_notes {
            return Err(ServiceError::PermissionDenied);
        }
        let filter = search::Filters::parse(&request.query);
        let projects: HashMap<_, _> = self
            .projects
            .iter()
            .map(|p| (p.id, p.name.as_str()))
            .collect();
        let mut matches: Vec<_> = self
            .items
            .iter()
            .filter(|i| {
                filter.accepts_with_notes(
                    i,
                    self.query.reference_date,
                    || {
                        i.project
                            .and_then(|id| projects.get(&id).copied())
                            .unwrap_or("")
                    },
                    request.include_notes,
                )
            })
            .collect();
        matches.sort_by_key(|item| item.done);
        Ok(Page::new(matches, request.page)?.map(TaskSummary::from))
    }

    pub fn get_task(&self, request: GetTaskRequest) -> Result<TaskDetail> {
        if request.id.0 <= 0 {
            return Err(ServiceError::InvalidId);
        }
        if request.include_notes && !self.policy.allow_task_notes {
            return Err(ServiceError::PermissionDenied);
        }
        let item = self
            .items
            .iter()
            .find(|i| i.id == request.id.0)
            .ok_or(ServiceError::TaskNotFound(request.id))?;
        let project = item
            .project
            .and_then(|id| self.projects.iter().find(|p| p.id == id));
        Ok(TaskDetail {
            parent_title: item
                .parent
                .and_then(|id| self.items.iter().find(|i| i.id == id))
                .map(|p| p.title.clone()),
            project_name: project.map(|p| p.name.clone()),
            column_name: project
                .and_then(|p| p.columns.iter().find(|c| Some(c.id) == item.column))
                .map(|c| c.name.clone()),
            task: TaskSummary::from(item),
            completed_on: item.completed_on,
            child_ids: children(&self.items, TaskId(item.id))
                .map(|i| TaskId(i.id))
                .collect(),
            repeat: item.schedule.repeat.into(),
            anchor: item.schedule.anchor,
            notes: request.include_notes.then(|| item.notes.clone()),
        })
    }
}
