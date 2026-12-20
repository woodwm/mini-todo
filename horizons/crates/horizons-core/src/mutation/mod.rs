//! Version 1 task mutations. The caller supplies an initialized database and a trusted
//! identity, policy and local clock. This module does not open profiles or expose IPC.
mod engine;
mod error;
mod policy;
mod receipt;
mod request;
mod types;
mod validation;

pub use error::*;
pub use policy::*;
pub use request::*;
pub use types::*;

use crate::store::revisions;
use chrono::{DateTime, FixedOffset, Local, Utc};
use mini_todo_core::Database;
use std::sync::Arc;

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

    pub fn apply(&self, request: MutationRequest) -> Result<MutationResult> {
        let now = self.clock.now();
        let key = self.validate(&request, now)?;
        self.database.with_transaction(|tx| {
            if request.generation != revisions::generation(tx)? {
                return Err(Code::ProfileGenerationChanged.into());
            }
            if let Some(replayed) = key.replay(tx, &self.context, &request)? {
                return Ok(replayed);
            }
            let result = engine::run(
                tx,
                &request.operations,
                &self.context.policy,
                now.date_naive(),
            )?;
            let changed = result.inverse.is_some();
            let changes = ChangeSet {
                id: tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?,
                workspace_id: self.context.workspace_id.clone(),
                actor: self.context.actor.clone(),
                created_at: now.with_timezone(&Utc),
                operations: result.results,
            };
            key.record(tx, &request, &changes, now.timestamp())?;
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
        })
    }
}
