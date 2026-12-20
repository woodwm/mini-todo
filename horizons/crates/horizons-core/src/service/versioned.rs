//! Obtain the visible object and its precondition from the same committed database state.
use super::*;
use crate::store::{queries, revisions};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Versioned<T> {
    pub generation: String,
    pub revision: String,
    pub data: T,
}

impl HorizonsService {
    /// Required for creation requests that have no existing target.
    pub fn generation(&self) -> Result<String> {
        self.database
            .with_connection(revisions::generation)
            .map_err(|_| ServiceError::StorageError)
    }

    pub fn versioned_task(&self, request: GetTaskRequest) -> Result<Versioned<TaskDetail>> {
        let id = request.id;
        self.versioned(
            Some(id),
            request.include_notes,
            |snapshot| snapshot.get_task(request),
            |tx| revisions::task(tx, id.0),
        )
    }

    pub fn versioned_project(&self, id: ProjectId) -> Result<Versioned<ProjectDetail>> {
        self.versioned(
            None,
            false,
            |snapshot| snapshot.get_project(id),
            |tx| revisions::project(tx, id.0),
        )
    }

    fn versioned<T>(
        &self,
        task: Option<TaskId>,
        notes: bool,
        project: impl FnOnce(&PlanningSnapshot) -> Result<T>,
        revision: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<i64>,
    ) -> Result<Versioned<T>> {
        if notes && !self.policy.allow_task_notes {
            return Err(ServiceError::PermissionDenied);
        }
        self.validate_date()?;
        let (items, boards, generation, rev) = self
            .database
            .with_connection(|c| {
                let tx = c.unchecked_transaction()?;
                let (items, boards) = match task {
                    Some(id) => queries::task_snapshot(&tx, id.0, notes)?,
                    None => (
                        queries::query_items(&tx, None, notes)?,
                        queries::projects(&tx)?,
                    ),
                };
                let generation = revisions::generation(&tx)?;
                // Check visibility before reporting any lookup failure for a hidden target.
                let rev = revision(&tx);
                tx.commit()?;
                Ok((items, boards, generation, rev))
            })
            .map_err(|_| ServiceError::StorageError)?;
        let data = project(&self.project_snapshot(items, boards))?;
        Ok(Versioned {
            generation,
            revision: rev.map_err(|_| ServiceError::StorageError)?.to_string(),
            data,
        })
    }
}
