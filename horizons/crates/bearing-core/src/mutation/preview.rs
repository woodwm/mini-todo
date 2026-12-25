//! Preview executes the real command pipeline against a private SQLite copy.
//! A plan is an in-process value, never a caller-supplied list of approved changes.
use super::*;
use crate::{
    domain::{Item, Repeat},
    service::{ApiHorizon, ColumnId, ProjectId, TaskId, TaskSummary, TimeBlock},
    store::queries,
};
use chrono::NaiveDate;
use rusqlite::{
    Connection,
    backup::{Backup, StepResult},
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

pub struct PreparedPlan {
    request: MutationRequest,
    context: ExecutionContext,
    token: String,
}

#[derive(Serialize)]
pub struct MutationPreview {
    pub api_version: u8,
    /// Consistency check for a later call from another session. Grants no permissions.
    pub preview_token: String,
    /// Net before and after values for each targeted task and follow-up.
    pub changes: Vec<PreviewChange>,
    pub warnings: Vec<PreviewWarning>,
    #[serde(skip)]
    pub plan: PreparedPlan,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreviewTarget {
    Existing {
        id: TaskId,
    },
    Created {
        operation_index: usize,
        temp_ref: Option<String>,
    },
    Occurrence {
        operation_index: usize,
    },
}

#[derive(Debug, Serialize)]
pub struct PreviewTask {
    pub title: String,
    pub completed: bool,
    pub completed_on: Option<NaiveDate>,
    pub priority: bool,
    pub tags: Vec<String>,
    pub horizon: ApiHorizon,
    pub period_start: Option<NaiveDate>,
    pub scheduled_end: Option<NaiveDate>,
    pub block: Option<TimeBlock>,
    pub repeat: Cadence,
    pub deadline: Option<NaiveDate>,
    pub parent: Option<PreviewTarget>,
    pub project_id: Option<ProjectId>,
    pub column_id: Option<ColumnId>,
}

#[derive(Debug, Serialize)]
pub struct PreviewChange {
    pub target: PreviewTarget,
    pub operation_indices: Vec<usize>,
    pub changed: bool,
    pub before: Option<PreviewTask>,
    pub after: PreviewTask,
    pub notes_changed: bool,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WarningKind {
    #[serde(rename = "scheduled_after_deadline")]
    DeadlineOverrun,
    #[serde(rename = "scheduled_in_past")]
    InPast,
    #[serde(rename = "recurrence_removed")]
    RecurrenceCleared,
    #[serde(rename = "time_block_removed")]
    TimeCleared,
    #[serde(rename = "possible_duplicate")]
    DuplicateTitle,
    #[serde(rename = "time_overlap")]
    Overlap,
}

#[derive(Debug, Serialize)]
pub struct PreviewWarning {
    pub target: PreviewTarget,
    pub kind: WarningKind,
}

impl MutationService {
    pub fn preview(&self, request: MutationRequest) -> Result<MutationPreview> {
        // A preview compares tasks. These change boards, places or what exists.
        if request.operations.iter().any(|op| {
            matches!(
                op,
                Operation::DeleteTask { .. }
                    | Operation::OrderTasks { .. }
                    | Operation::CreateProject { .. }
                    | Operation::RenameProject { .. }
                    | Operation::SetColumns { .. }
                    | Operation::DeleteProject { .. }
            )
        }) {
            return Err(Code::InvalidOperation.into());
        }
        let now = self.clock.now();
        let key = self.validate(&request, now)?;
        let mut scratch = Connection::open_in_memory()?;
        let copied = self
            .database
            .with_connection(|source| Backup::new(source, &mut scratch)?.step(-1))?;
        if !matches!(copied, StepResult::Done) {
            return Err(Code::ProfileBusy.into());
        }
        scratch.execute_batch("PRAGMA foreign_keys=ON; PRAGMA temp_store=MEMORY;")?;
        let tx = scratch.transaction()?;
        if request.generation != revisions::generation(&tx)? {
            return Err(Code::ProfileGenerationChanged.into());
        }
        if key.replay(&tx, &self.context, &request)?.is_some() {
            return Err(Code::IdempotencyConflict.into());
        }
        let day = now.date_naive();
        let token = key.preview_token(&self.context, revisions::counter(&tx)?, now)?;
        let policy = &self.context.policy;
        let projects = queries::projects(&tx)?;
        let visible = |i: &Item| policy.visible(i, &projects);
        let boards: HashSet<_> = projects
            .iter()
            .filter(|p| policy.can_see(p))
            .map(|p| p.id)
            .collect();
        // A completion can create an occurrence with inherited notes. All
        // other note changes go through a details edit.
        let compare_notes = policy.read.allow_task_notes
            && request.operations.iter().any(|op| {
                matches!(
                    op,
                    Operation::UpdateTask { .. }
                        | Operation::SetCompletion {
                            completed: true,
                            ..
                        }
                )
            });
        let read = || -> Result<HashMap<i64, Item>> {
            Ok(queries::query_items(&tx, None, compare_notes)?
                .into_iter()
                .filter(visible)
                .map(|i| (i.id, i))
                .collect())
        };
        let before = read()?;
        let execution = engine::run(&tx, &request.operations, policy, day)?;
        let after = read()?;
        let mut identities = HashMap::new();
        let mut order = Vec::new();
        let mut affected: HashMap<i64, Vec<usize>> = HashMap::new();
        let mut changed = HashSet::new();
        for op in execution.results {
            let operation_index = op.operation_index;
            let task = op.task_id.ok_or(Code::StorageError)?;
            let identity = if op.created {
                PreviewTarget::Created {
                    operation_index,
                    temp_ref: op.reference,
                }
            } else {
                PreviewTarget::Existing { id: task }
            };
            for (id, target) in [
                (Some(task), identity),
                (op.occurrence, PreviewTarget::Occurrence { operation_index }),
            ] {
                let Some(TaskId(id)) = id else { continue };
                identities.entry(id).or_insert_with(|| {
                    order.push(id);
                    target
                });
                affected.entry(id).or_default().push(operation_index);
                if op.changed {
                    changed.insert(id);
                }
            }
        }

        let mut warnings = Vec::new();
        let mut changes = Vec::new();
        for id in order {
            let target = identities[&id].clone();
            let old = before.get(&id);
            let new = after.get(&id).ok_or(Code::PermissionDenied)?;
            let changed = changed.contains(&id);
            if changed {
                warn(old, new, &after, day, |kind| {
                    warnings.push(PreviewWarning {
                        target: target.clone(),
                        kind,
                    })
                });
            }
            changes.push(PreviewChange {
                target,
                operation_indices: affected.remove(&id).unwrap_or_default(),
                changed,
                before: old.map(|i| summary(i, &before, &identities, &boards)),
                after: summary(new, &after, &identities, &boards),
                notes_changed: old.map_or("", |i| i.notes.as_str()) != new.notes,
            });
        }
        Ok(MutationPreview {
            api_version: 1,
            preview_token: token.clone(),
            changes,
            warnings,
            plan: PreparedPlan {
                request,
                context: self.context.clone(),
                token,
            },
        })
    }

    pub fn apply_preview(&self, plan: PreparedPlan) -> Result<MutationResult> {
        if self.context != plan.context {
            return Err(Code::PreviewStale.into());
        }
        self.apply_with_preview(plan.request, &plan.token)
    }

    /// Recheck a previous preview under the same transaction as the write.
    /// This token binds the request and observed state. The host must still
    /// authorize the caller and obtain any required user approval separately.
    pub fn apply_with_preview(
        &self,
        request: MutationRequest,
        token: &str,
    ) -> Result<MutationResult> {
        self.apply_checked(request, Some(token), None)
    }
}

fn summary(
    item: &Item,
    visible: &HashMap<i64, Item>,
    targets: &HashMap<i64, PreviewTarget>,
    boards: &HashSet<i64>,
) -> PreviewTask {
    let task = TaskSummary::from(item);
    let project_id = task.project_id.filter(|id| boards.contains(&id.0));
    let parent = item.parent.filter(|id| visible.contains_key(id)).map(|id| {
        targets
            .get(&id)
            .cloned()
            .unwrap_or(PreviewTarget::Existing { id: TaskId(id) })
    });
    PreviewTask {
        title: task.title,
        completed: task.completed,
        completed_on: item.completed_on,
        priority: task.priority,
        tags: task.tags,
        horizon: task.horizon,
        period_start: task.period_start,
        scheduled_end: task.scheduled_end,
        block: task.block,
        deadline: task.deadline,
        repeat: match item.schedule.repeat {
            Repeat::Off => Cadence::Off,
            Repeat::Daily => Cadence::Daily,
            Repeat::Weekly => Cadence::Weekly,
            Repeat::Monthly => Cadence::Monthly,
            Repeat::Yearly => Cadence::Yearly,
        },
        parent,
        project_id,
        column_id: project_id.and(task.column_id),
    }
}

fn warn(
    old: Option<&Item>,
    task: &Item,
    visible: &HashMap<i64, Item>,
    day: NaiveDate,
    mut emit: impl FnMut(WarningKind),
) {
    if let Some(old) = old {
        if old.schedule.repeat != Repeat::Off && task.schedule.repeat == Repeat::Off {
            emit(WarningKind::RecurrenceCleared);
        }
        if old.schedule.block.is_some() && task.schedule.block.is_none() {
            emit(WarningKind::TimeCleared);
        }
    }
    if task.done {
        return;
    }
    if task
        .day_range()
        .zip(task.deadline)
        .is_some_and(|((_, end), d)| end > d)
    {
        emit(WarningKind::DeadlineOverrun);
    }
    if task.overdue(day) {
        emit(WarningKind::InPast);
    }
    let others = || visible.values().filter(|i| i.id != task.id && !i.done);
    if old.is_none_or(|i| i.title != task.title) {
        let title = task.title.trim().to_lowercase();
        if others().any(|other| other.title.trim().to_lowercase() == title) {
            emit(WarningKind::DuplicateTitle);
        }
    }
    if let Some((start, end)) = task.schedule.block
        && others().any(|other| {
            other.period == task.period
                && other
                    .schedule
                    .block
                    .is_some_and(|(a, b)| a < end && start < b)
        })
    {
        emit(WarningKind::Overlap);
    }
}
