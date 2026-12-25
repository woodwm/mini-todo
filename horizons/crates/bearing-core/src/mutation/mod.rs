//! Version 1 task mutations. The caller supplies an initialized database and a trusted
//! identity, policy and local clock. This module does not open profiles or expose IPC.
//!
//! ```
//! use bearing_core::{Workspace, mutation::*, service::QueryContext};
//! use std::sync::Arc;
//! # fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
//! let dir = tempfile::tempdir()?;
//! let now = LocalClock.now();
//! let day = now.date_naive();
//! let workspace = Workspace::open(dir.path(), false, day)?;
//! let ctx = ExecutionContext {
//!     workspace_id: "demo".into(),
//!     actor: Actor { id: "sample".into(), kind: ActorKind::DesktopUser },
//!     policy: MutationPolicy::full(),
//!     timezone: "Local".into(),
//! };
//! let reads = workspace.queries(QueryContext {
//!     reference_date: day, timezone: ctx.timezone.clone(),
//! }, ctx.policy.read);
//! let writes = workspace.mutations(ctx, Arc::new(LocalClock));
//! let request = MutationRequest::from_json(&serde_json::to_vec(&serde_json::json!({
//!     "api_version": 1, "generation": reads.generation()?,
//!     "request_id": format!("{}-demo1", now.timestamp()),
//!     "operations": [
//!         {"op":"create_task", "ref":"draft", "title":"Draft proposal"},
//!         {"op":"create_task", "title":"Collect figures", "parent":{"temp_ref":"draft"}}
//!     ]
//! }))?)?;
//! let preview = writes.preview(request.clone())?;
//! assert_eq!(preview.changes.len(), 2);
//! // Present the summaries and warnings before accepting the plan.
//! let applied = writes.apply_preview(preview.plan)?;
//! assert_eq!(applied.status, Status::Applied);
//! assert!(writes.apply(request.clone())?.replayed);
//! writes.undo(&applied.change_set.id)?;
//! assert_eq!(writes.apply(request)?.status, Status::Undone);
//! # Ok(())
//! # }
//! ```
mod engine;
mod error;
mod policy;
mod preview;
mod receipt;
mod request;
mod types;
mod undo;
mod validation;

pub use error::*;
pub use policy::*;
pub use preview::*;
pub use request::*;
pub use types::*;

use crate::store::revisions;
use chrono::{DateTime, FixedOffset, Local, Utc};
use mini_todo_core::Database;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
pub trait Clock: Send + Sync {
    /// Return the current instant with the workspace's applicable UTC offset.
    fn now(&self) -> DateTime<FixedOffset>;
}
pub struct LocalClock;
impl Clock for LocalClock {
    fn now(&self) -> DateTime<FixedOffset> {
        Local::now().fixed_offset()
    }
}

pub struct MutationService {
    database: Arc<Database>,
    context: ExecutionContext,
    clock: Arc<dyn Clock>,
    history: Mutex<VecDeque<undo::UndoEntry>>,
}

impl MutationRequest {
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > 1_048_576 {
            return Err(Code::BatchLimitExceeded.into());
        }
        serde_json::from_slice(bytes).map_err(|_| Code::InvalidOperation.into())
    }
}

impl MutationService {
    pub fn new(database: Arc<Database>, context: ExecutionContext, clock: Arc<dyn Clock>) -> Self {
        Self {
            database,
            context,
            clock,
            history: Mutex::default(),
        }
    }

    fn validate(
        &self,
        request: &MutationRequest,
        now: DateTime<FixedOffset>,
    ) -> Result<receipt::Key> {
        if request.api_version != 1 || self.context.timezone.trim().is_empty() {
            return Err(Code::InvalidOperation.into());
        }
        self.context.policy.authorize(&request.operations)?;
        receipt::Key::new(&self.context, request, now.timestamp())
    }

    /// Check for authorized retries before a host starts side effects such as
    /// daily backup. A new request is always rechecked in the apply transaction.
    pub fn check_retry(
        &self,
        request: &MutationRequest,
        preview_token: Option<&str>,
    ) -> Result<Option<MutationResult>> {
        self.database.with_transaction(|tx| {
            let now = self.clock.now();
            let key = self.validate(request, now)?;
            self.check_submission(tx, request, &key, preview_token, now)
        })
    }

    fn check_submission(
        &self,
        tx: &rusqlite::Transaction<'_>,
        request: &MutationRequest,
        key: &receipt::Key,
        token: Option<&str>,
        now: DateTime<FixedOffset>,
    ) -> Result<Option<MutationResult>> {
        if request.generation != revisions::generation(tx)? {
            return Err(Code::ProfileGenerationChanged.into());
        }
        let replay = key.replay(tx, &self.context, request)?;
        if replay.is_none()
            && let Some(token) = token
            && token != key.preview_token(&self.context, revisions::counter(tx)?, now)?
        {
            return Err(Code::PreviewStale.into());
        }
        Ok(replay)
    }

    pub fn apply(&self, request: MutationRequest) -> Result<MutationResult> {
        self.apply_checked(request, None, None)
    }

    /// Apply an edit that a client made earlier. An origin in the future counts
    /// as now, and an ID that is in use is refused as [`Code::InvalidId`].
    pub fn apply_from(&self, request: MutationRequest, origin: Origin) -> Result<MutationResult> {
        self.apply_checked(request, None, Some(origin))
    }

    fn apply_checked(
        &self,
        request: MutationRequest,
        preview_token: Option<&str>,
        origin: Option<Origin>,
    ) -> Result<MutationResult> {
        // Serialize the commit and publication of the inverse with session undo.
        let mut history = self.history.lock().map_err(|_| Code::StorageError)?;
        let mut entry = None;
        let result = self
            .database
            .with_transaction(|tx| -> Result<MutationResult> {
                let now = self.clock.now();
                let key = self.validate(&request, now)?;

                if let Some(replay) =
                    self.check_submission(tx, &request, &key, preview_token, now)?
                {
                    return Ok(replay);
                }
                let before = revisions::counter(tx)?;
                let today = now.date_naive();
                let run = |day, id| {
                    engine::run_as(tx, &request.operations, &self.context.policy, day, id)
                };
                let result = match origin {
                    Some(Origin { at, day, id }) => {
                        crate::sync::dated(tx, at, || run(day.min(today), id))?
                    }
                    None => run(today, None)?,
                };
                let changed = result.inverse.is_some();
                let changes = ChangeSet {
                    id: tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?,
                    workspace_id: self.context.workspace_id.clone(),
                    actor: self.context.actor.clone(),
                    created_at: now.with_timezone(&Utc),
                    operations: result.results,
                };
                key.record(tx, &request, &changes, now.timestamp())?;
                if self.context.policy.allow_undo
                    && let Some(inverse) = result.inverse
                {
                    entry = Some(undo::UndoEntry::capture(
                        tx,
                        before,
                        &changes,
                        &request.generation,
                        inverse,
                    )?);
                }
                Ok(MutationResult {
                    api_version: 1,
                    status: if changed {
                        Status::Applied
                    } else {
                        Status::Unchanged
                    },
                    change_set: changes,
                    replayed: false,
                })
            })?;
        if let Some(entry) = entry {
            if history.len() == 100 {
                history.pop_front();
            }
            history.push_back(entry);
        }
        Ok(result)
    }
}
