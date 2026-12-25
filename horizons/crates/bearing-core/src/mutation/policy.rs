use super::*;
use crate::domain::{Item, Project};
use crate::service::AccessPolicy;
use std::collections::{HashMap, HashSet};

/// Trusted host permissions. These cannot be supplied by a mutation request.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
pub struct MutationPolicy {
    pub read: AccessPolicy,
    pub allow_create: bool,
    pub allow_edit: bool,
    pub allow_complete: bool,
    pub allow_schedule: bool,
    pub allow_assign: bool,
    pub allow_reparent: bool,
    pub allow_note_writes: bool,
    pub allow_delete: bool,
    pub allow_order: bool,
    /// Create, change and delete boards and their columns.
    pub allow_boards: bool,
    pub allow_batch: bool,
    pub allow_undo: bool,
    pub max_batch_size: usize,
}

impl Default for MutationPolicy {
    fn default() -> Self {
        Self {
            read: AccessPolicy::default(),
            allow_create: false,
            allow_edit: false,
            allow_complete: false,
            allow_schedule: false,
            allow_assign: false,
            allow_reparent: false,
            allow_note_writes: false,
            allow_delete: false,
            allow_order: false,
            allow_boards: false,
            allow_batch: false,
            allow_undo: false,
            max_batch_size: 100,
        }
    }
}

impl MutationPolicy {
    /// Single, unassigned Inbox captures.
    pub fn capture() -> Self {
        Self {
            allow_create: true,
            ..Self::default()
        }
    }

    /// Single-task planning without editing parent relationships or notes.
    pub fn planner() -> Self {
        Self {
            allow_edit: true,
            allow_complete: true,
            allow_schedule: true,
            allow_assign: true,
            ..Self::capture()
        }
    }

    /// Notes, archived projects, deleting, ordering and changing boards remain
    /// opt-in even for this preset.
    pub fn full() -> Self {
        Self {
            allow_reparent: true,
            allow_batch: true,
            allow_undo: true,
            ..Self::planner()
        }
    }

    pub(super) fn authorize(&self, ops: &[Operation]) -> Result<()> {
        if ops.is_empty() {
            return Err(Code::InvalidOperation.into());
        }
        if ops.len() > self.max_batch_size.min(100) {
            return Err(Code::BatchLimitExceeded.into());
        }
        if ops.len() > 1 && !self.allow_batch {
            return Err(Code::PermissionDenied.into());
        }
        for (index, op) in ops.iter().enumerate() {
            let allowed = match op {
                Operation::CreateTask {
                    schedule,
                    project,
                    parent,
                    ..
                } => {
                    self.allow_create
                        && (schedule.is_none() || self.allow_schedule)
                        && (project.is_none() || self.allow_assign)
                        && (parent.is_none() || self.allow_reparent)
                }
                Operation::UpdateTask { notes, .. } => {
                    self.allow_edit
                        && (notes.unchanged()
                            || (self.allow_note_writes && self.read.allow_task_notes))
                }
                Operation::SetPriority { .. } => self.allow_edit,
                Operation::SetCompletion { .. } => self.allow_complete,
                Operation::SetDeadline { .. }
                | Operation::SetSchedule { .. }
                | Operation::SetRecurrence { .. } => self.allow_schedule,
                Operation::AssignTask { .. } => self.allow_assign,
                Operation::SetParent { .. } => self.allow_reparent,
                Operation::DeleteTask { .. } => self.allow_delete,
                Operation::OrderTasks { .. } => self.allow_order,
                Operation::CreateProject { .. }
                | Operation::RenameProject { .. }
                | Operation::SetColumns { .. }
                | Operation::DeleteProject { .. } => self.allow_boards,
            };
            if !allowed {
                return Err(Error::new(Code::PermissionDenied).at(index));
            }
        }
        Ok(())
    }

    pub(super) fn can_see(&self, project: &Project) -> bool {
        project.template.is_none() && (!project.archived || self.read.allow_archived_projects)
    }

    pub(super) fn visible(&self, item: &Item, projects: &[Project]) -> bool {
        // A deleted board leaves its ID on the task for desktop undo. As on
        // the read side, those tasks are visible as unassigned.
        item.project
            .and_then(|id| projects.iter().find(|p| p.id == id))
            .is_none_or(|p| self.can_see(p))
    }

    pub(super) fn check_relationships(
        &self,
        op: &Operation,
        item: Option<&Item>,
        items: &[Item],
        projects: &[Project],
        creates_occurrence: bool,
    ) -> Result<()> {
        // An occurrence inherits the board, parent and schedule of the completed
        // task. It is a new task, even though it was not an explicit CreateTask.
        if creates_occurrence {
            let original = item.ok_or(Code::TaskNotFound)?;
            if !self.allow_create
                || !self.allow_schedule
                || (original.project.is_some() && !self.allow_assign)
                || (original.parent.is_some() && !self.allow_reparent)
            {
                return Err(Code::PermissionDenied.into());
            }
        }
        // Changing completion or parent, or deleting, updates another task's progress.
        // The engine resolves temporary references to visible tasks created
        // earlier in this batch. Check inherited and existing chains as well.
        let old = match op {
            Operation::SetCompletion { .. }
            | Operation::SetParent { .. }
            | Operation::DeleteTask { .. }
            | Operation::AssignTask { .. } => item.and_then(|i| i.parent),
            _ => None,
        };
        let new = match op.parent() {
            Some(Target::Existing { id, .. }) => Some(id.0),
            _ => None,
        };
        if old.is_none() && new.is_none() {
            return Ok(());
        }
        let by_id: HashMap<_, _> = items.iter().map(|i| (i.id, i)).collect();
        for mut parent in [old, new] {
            let mut seen = HashSet::new();
            while let Some(id) = parent {
                if !seen.insert(id) {
                    return Err(Code::InvalidParent.into());
                }
                let task = by_id
                    .get(&id)
                    .filter(|p| self.visible(p, projects))
                    .ok_or_else(|| Error::new(Code::TaskNotFound).field("parent"))?;
                parent = task.parent;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::{ApiHorizon, ProjectId, TaskId};

    fn target() -> Target {
        Target::Existing {
            id: TaskId(1),
            expected_revision: "1".into(),
        }
    }

    fn create(schedule: Option<When>, project: Option<Board>, parent: Option<Target>) -> Operation {
        Operation::CreateTask {
            reference: None,
            title: "Inbox".into(),
            schedule,
            parent,
            project,
        }
    }

    fn capture() -> Operation {
        create(None, None, None)
    }

    #[test]
    fn capture_requires_separate_grants_for_each_embedded_action() {
        let policy = MutationPolicy::capture();
        assert!(policy.authorize(&[capture()]).is_ok());
        let board = Board {
            id: ProjectId(2),
            column_id: None,
            expected_revision: "1".into(),
        };
        let when = When {
            horizon: ApiHorizon::Week,
            date: Some("2027-01-01".parse().unwrap()),
            end_date: None,
            start: None,
            end: None,
            repeat: None,
        };
        for op in [
            create(None, None, Some(target())),
            create(None, Some(board), None),
            create(Some(when), None, None),
        ] {
            assert_eq!(
                policy.authorize(&[op]).unwrap_err().code,
                Code::PermissionDenied
            );
        }
    }

    #[test]
    fn batch_and_note_permissions_apply_to_every_operation() {
        let notes = |notes| Operation::UpdateTask {
            target: target(),
            title: Patch::Unchanged,
            notes,
            add_tags: vec![],
            remove_tags: vec![],
        };
        let mut policy = MutationPolicy::full();
        for patch in [Patch::Set("secret".into()), Patch::Clear] {
            let err = policy.authorize(&[capture(), notes(patch)]).unwrap_err();
            assert_eq!(err.operation_index, Some(1));
            assert_eq!(err.code, Code::PermissionDenied);
            assert!(!serde_json::to_string(&err).unwrap().contains("secret"));
        }
        policy.allow_note_writes = true;
        assert!(policy.authorize(&[notes(Patch::Clear)]).is_err());
        policy.read.allow_task_notes = true;
        assert!(policy.authorize(&[notes(Patch::Clear)]).is_ok());
        policy.max_batch_size = usize::MAX;
        assert!(policy.authorize(&vec![capture(); 100]).is_ok());
        assert_eq!(
            policy.authorize(&vec![capture(); 101]).unwrap_err().code,
            Code::BatchLimitExceeded
        );
        policy.max_batch_size = 1;
        assert_eq!(
            policy.authorize(&[capture(), capture()]).unwrap_err().code,
            Code::BatchLimitExceeded
        );
        assert_eq!(
            MutationPolicy::planner()
                .authorize(&[capture(), capture()])
                .unwrap_err()
                .code,
            Code::PermissionDenied
        );
        assert!(policy.authorize(&[]).is_err());
    }
}
