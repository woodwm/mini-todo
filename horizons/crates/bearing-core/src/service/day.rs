//! One day and the backlog, with what an editor needs to change any task shown.
use super::{HorizonsService, RepeatRule, Result, ServiceError, TaskSummary, agenda};
use crate::{
    domain::Item,
    store::{queries, revisions},
};
use chrono::NaiveDate;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Serialize)]
pub struct DayPlan {
    pub generation: String,
    pub today: NaiveDate,
    pub day: NaiveDate,
    /// Scheduled for the day or due on it. Timed tasks first, then starred ones.
    pub open: Vec<EditableTask>,
    pub done: Vec<EditableTask>,
    /// The same tasks as the desktop's Backlog, whatever the day.
    pub backlog: Vec<EditableTask>,
}

#[derive(Debug, Serialize)]
pub struct EditableTask {
    #[serde(flatten)]
    pub task: TaskSummary,
    pub revision: String,
    pub repeat: RepeatRule,
    pub project_name: Option<String>,
}

impl HorizonsService {
    /// Tasks and revisions come from the same committed state.
    pub fn day_plan(&self, day: NaiveDate) -> Result<DayPlan> {
        self.validate_date()?;
        super::DateRange {
            start: day,
            end: day,
        }
        .validate()?;
        let (items, projects, generation, revisions) = self
            .database
            .with_connection(|c| {
                let tx = c.unchecked_transaction()?;
                let items = queries::query_items(&tx, None, false)?;
                let projects = queries::projects(&tx)?;
                let revisions: HashMap<i64, i64> = tx
                    .prepare("SELECT task_id,revision FROM task_revisions")?
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?;
                Ok((items, projects, revisions::generation(&tx)?, revisions))
            })
            .map_err(|_| ServiceError::StorageError)?;
        let snapshot = self.project_snapshot(items, projects);
        let today = self.query.reference_date;
        let task = |item: &Item| -> Result<EditableTask> {
            let revision = revisions.get(&item.id).ok_or(ServiceError::StorageError)?;
            let board = |id| snapshot.projects.iter().find(|p| p.id == id);
            Ok(EditableTask {
                task: item.into(),
                revision: revision.to_string(),
                repeat: item.schedule.repeat.into(),
                project_name: item.project.and_then(board).map(|p| p.name.clone()),
            })
        };
        let mut open: Vec<_> = snapshot
            .items
            .iter()
            .filter(|i| !i.done && (i.scheduled_on(day) || i.deadline == Some(day)))
            .collect();
        open.sort_by_key(|i| (i.schedule.block.map_or(u16::MAX, |b| b.0), !i.priority));
        let done = snapshot.items.iter();
        let done = done.filter(|i| i.done && agenda::counts_today(i, day));
        let backlog = snapshot.items.iter().filter(|i| i.in_backlog(today));
        Ok(DayPlan {
            open: open.into_iter().map(task).collect::<Result<_>>()?,
            done: done.map(task).collect::<Result<_>>()?,
            backlog: backlog.map(task).collect::<Result<_>>()?,
            generation,
            today,
            day,
        })
    }
}
