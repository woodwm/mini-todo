//! The whole planner for a client that keeps its own copy, or only what
//! changed since it last asked.
use super::{
    ColumnId, HorizonsService, ProjectId, RepeatRule, Result, ServiceError, TaskId, TaskSummary,
};
use crate::store::{queries, revisions};
use chrono::NaiveDate;
use serde::Serialize;
use std::collections::HashMap;

/// What the client already holds.
#[derive(Debug, Clone)]
pub struct Held {
    pub generation: String,
    pub counter: i64,
}

#[derive(Debug, Serialize)]
pub struct PlannerCopy {
    pub generation: String,
    /// Send it back next time. It only grows within a generation.
    pub counter: String,
    pub today: NaiveDate,
    /// Absent if nothing changed.
    pub changes: Option<PlannerChanges>,
}

#[derive(Debug, Serialize)]
pub struct PlannerChanges {
    /// Whether `tasks` has every task instead of the changed ones.
    pub full: bool,
    /// Every visible task in board order. A held task that is missing here is gone.
    pub order: Vec<TaskId>,
    pub tasks: Vec<PlannerTask>,
    /// Always complete, favourites first.
    pub projects: Vec<PlannerProject>,
}

#[derive(Debug, Serialize)]
pub struct PlannerTask {
    #[serde(flatten)]
    pub task: TaskSummary,
    pub revision: String,
    pub repeat: RepeatRule,
    /// The day of the month that a monthly or yearly repetition returns to.
    pub anchor: Option<u32>,
    pub completed_on: Option<NaiveDate>,
    pub notes: String,
}

#[derive(Debug, Serialize)]
pub struct PlannerProject {
    pub id: ProjectId,
    pub name: String,
    pub favourite: bool,
    pub revision: String,
    pub columns: Vec<PlannerColumn>,
}

#[derive(Debug, Serialize)]
pub struct PlannerColumn {
    pub id: ColumnId,
    pub name: String,
    /// An index into the desktop's column colours.
    pub color: usize,
}

impl HorizonsService {
    /// Notes are included, so the policy must allow them. Tasks and revisions
    /// come from the same committed state.
    pub fn planner(&self, held: Option<Held>) -> Result<PlannerCopy> {
        if !self.policy.allow_task_notes {
            return Err(ServiceError::PermissionDenied);
        }
        self.validate_date()?;
        let today = self.query.reference_date;
        let revisions_of = |c: &rusqlite::Connection, sql: &str| {
            c.prepare(sql)?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<HashMap<i64, i64>>>()
        };
        let (generation, counter, rows) = self
            .database
            .with_connection(|c| {
                let tx = c.unchecked_transaction()?;
                let generation = revisions::generation(&tx)?;
                let counter = revisions::counter(&tx)?;
                let current = held
                    .as_ref()
                    .is_some_and(|h| h.generation == generation && h.counter == counter);
                let rows = if current {
                    None
                } else {
                    Some((
                        queries::query_items(&tx, None, true)?,
                        queries::projects(&tx)?,
                        revisions_of(&tx, "SELECT task_id,revision FROM task_revisions")?,
                        revisions_of(&tx, "SELECT project_id,revision FROM project_revisions")?,
                    ))
                };
                Ok((generation, counter, rows))
            })
            .map_err(|_| ServiceError::StorageError)?;
        // A counter from the future belongs to a restored copy, so start again.
        let since = held
            .filter(|h| h.generation == generation && h.counter <= counter)
            .map(|h| h.counter);
        let changes = rows
            .map(|(items, projects, tasks, boards)| {
                let snapshot = self.project_snapshot(items, projects);
                let revision = |of: &HashMap<i64, i64>, id: i64| {
                    of.get(&id).copied().ok_or(ServiceError::StorageError)
                };
                let mut changed = Vec::new();
                for item in &snapshot.items {
                    let revision = revision(&tasks, item.id)?;
                    if since.is_none_or(|since| revision > since) {
                        changed.push(PlannerTask {
                            task: item.into(),
                            revision: revision.to_string(),
                            repeat: item.schedule.repeat.into(),
                            anchor: item.schedule.anchor,
                            completed_on: item.completed_on,
                            notes: item.notes.clone(),
                        });
                    }
                }
                let projects = snapshot.projects.iter().map(|project| {
                    Ok(PlannerProject {
                        id: ProjectId(project.id),
                        name: project.name.clone(),
                        favourite: project.favourite,
                        revision: revision(&boards, project.id)?.to_string(),
                        columns: project
                            .columns
                            .iter()
                            .map(|column| PlannerColumn {
                                id: ColumnId(column.id),
                                name: column.name.clone(),
                                color: column.color,
                            })
                            .collect(),
                    })
                });
                Ok(PlannerChanges {
                    full: since.is_none(),
                    order: snapshot.items.iter().map(|i| TaskId(i.id)).collect(),
                    tasks: changed,
                    projects: projects.collect::<Result<_>>()?,
                })
            })
            .transpose()?;
        Ok(PlannerCopy {
            generation,
            counter: counter.to_string(),
            today,
            changes,
        })
    }
}
