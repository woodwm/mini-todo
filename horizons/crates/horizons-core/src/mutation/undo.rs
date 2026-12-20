//! Session-only inverses. Receipts persist the outcome, never the private
//! pre-edit task contents needed to reverse the change.
use super::*;
use crate::{domain::Change, store};
use rusqlite::{Transaction, params};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Entity {
    Task(i64),
    Project(i64),
}

impl Entity {
    fn revision(self, tx: &Transaction<'_>) -> Result<i64> {
        Ok(match self {
            Self::Task(id) => revisions::task(tx, id)?,
            Self::Project(id) => revisions::project(tx, id)?,
        })
    }
}

type Guards = BTreeMap<Entity, i64>;

pub(super) struct UndoEntry {
    changes: ChangeSet,
    generation: String,
    inverse: Change,
    guards: Guards,
    before: i64,
    after: i64,
}

impl UndoEntry {
    pub(super) fn capture(
        tx: &Transaction<'_>,
        before_counter: i64,
        changes: &ChangeSet,
        generation: &str,
        inverse: Change,
    ) -> Result<Self> {
        // The triggers also advance old parents and boards on moves. Protect
        // current relationships even for edits which did not change membership.
        let mut tasks = tx.prepare("
            WITH touched AS (SELECT task_id FROM task_revisions WHERE revision>?1)
            SELECT task_id FROM touched
            UNION SELECT parent FROM placements JOIN touched ON item=task_id WHERE parent IS NOT NULL
            UNION SELECT item FROM placements JOIN touched ON previous=task_id
            UNION SELECT previous FROM placements JOIN touched ON item=task_id WHERE previous IS NOT NULL")?;
        let mut guards = Guards::new();
        let mut board =
            tx.prepare("SELECT project FROM placements WHERE item=?1 AND project IS NOT NULL")?;
        for row in tasks.query_map([before_counter], |r| r.get::<_, i64>(0))? {
            let id = row?;
            guards.insert(Entity::Task(id), revisions::task(tx, id)?);
            for project in board.query_map([id], |r| r.get::<_, i64>(0))? {
                let project = project?;
                guards.insert(Entity::Project(project), revisions::project(tx, project)?);
            }
        }
        let mut projects =
            tx.prepare("SELECT project_id,revision FROM project_revisions WHERE revision>?1")?;
        for row in projects.query_map([before_counter], |r| {
            Ok((Entity::Project(r.get(0)?), r.get(1)?))
        })? {
            let (entity, revision) = row?;
            guards.insert(entity, revision);
        }
        if guards.is_empty() {
            return Err(Code::StorageError.into());
        }
        Ok(Self {
            changes: changes.clone(),
            generation: generation.into(),
            inverse,
            guards,
            before: before_counter,
            after: revisions::counter(tx)?,
        })
    }

    fn reverse(&self, tx: &Transaction<'_>, context: &ExecutionContext) -> Result<()> {
        if self.generation != revisions::generation(tx)? {
            return Err(Code::ProfileGenerationChanged.into());
        }
        if self.changes.actor != context.actor || self.changes.workspace_id != context.workspace_id
        {
            return Err(Code::PermissionDenied.into());
        }
        for (&entity, &expected) in &self.guards {
            if entity.revision(tx)? != expected {
                return Err(Code::UndoConflict.into());
            }
        }
        let count = tx.execute(
            "UPDATE mutation_receipts SET undone=1
             WHERE workspace=?1 AND actor=?2 AND generation=?3 AND change_id=?4 AND undone=0",
            params![
                context.workspace_id,
                receipt::actor_key(&context.actor)?,
                self.generation,
                self.changes.id
            ],
        )?;
        if count != 1 {
            return Err(Code::UndoConflict.into());
        }
        let saved = store::execute_in(tx, self.inverse.clone(), false)?;
        if saved.outcomes.iter().any(|operation| !operation.changed) {
            return Err(Code::UndoConflict.into());
        }
        Ok(())
    }
}

impl MutationService {
    /// Reverse the latest effective change made through this service instance.
    /// A failed or conflicting undo leaves the receipt and history untouched.
    pub fn undo(&self, change_id: &str) -> Result<MutationResult> {
        if !self.context.policy.allow_undo {
            return Err(Code::PermissionDenied.into());
        }
        let mut history = self.history.lock().map_err(|_| Code::StorageError)?;
        let mut latest = history.iter().rev();
        let entry = latest
            .next()
            .filter(|e| e.changes.id == change_id)
            .ok_or(Code::UndoConflict)?;
        let previous = latest.next();
        let refreshed = self
            .database
            .with_transaction(|tx| -> Result<Option<(i64, Guards)>> {
                // Reversing a change generates fresh tokens even when it restores
                // exactly the prior values. Only rebase across a gap-free sequence:
                // never absorb another writer's edit into a previous undo guard.
                let contiguous = revisions::counter(tx)? == entry.after;
                entry.reverse(tx, &self.context)?;
                let Some(previous) = previous.filter(|p| {
                    contiguous && p.after == entry.before && p.generation == entry.generation
                }) else {
                    return Ok(None);
                };
                let mut guards = Guards::new();
                for &entity in previous.guards.keys() {
                    guards.insert(entity, entity.revision(tx)?);
                }
                Ok(Some((revisions::counter(tx)?, guards)))
            })?;
        let undone = history.pop_back().ok_or(Code::UndoConflict)?;
        if let (Some((after, guards)), Some(previous)) = (refreshed, history.back_mut()) {
            previous.after = after;
            previous.guards = guards;
        }
        Ok(MutationResult {
            api_version: 1,
            status: Status::Undone,
            change_set: undone.changes,
            replayed: false,
        })
    }
}
