use super::*;
use crate::store::queries;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};

const WINDOW: i64 = 30 * 86400;

#[derive(serde::Serialize, serde::Deserialize)]
struct Metadata {
    #[serde(flatten)]
    changes: ChangeSet,
    inherited_project: bool,
    inherited_parent: bool,
}

pub(super) struct Key {
    workspace: String,
    actor: String,
    digest: [u8; 32],
    expires: i64,
}

pub(super) fn actor_key(actor: &Actor) -> Result<String> {
    serde_json::to_string(actor).map_err(|_| Code::InvalidId.into())
}

impl Key {
    pub(super) fn new(ctx: &ExecutionContext, request: &MutationRequest, now: i64) -> Result<Self> {
        let (stamp, nonce) = request.request_id.split_once('-').ok_or(Code::InvalidId)?;
        let issued = stamp.parse::<i64>().map_err(|_| Code::InvalidId)?;
        if issued.to_string() != stamp
            || !(1..=128).contains(&nonce.len())
            || !nonce
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            || ctx.workspace_id.trim().is_empty()
            || ctx.actor.id.trim().is_empty()
        {
            return Err(Code::InvalidId.into());
        }
        let expires = issued.checked_add(WINDOW).ok_or(Code::InvalidId)?;
        if issued > now || now >= expires {
            return Err(Code::RequestExpired.into());
        }
        let payload = serde_json::to_vec(request).map_err(|_| Code::InvalidOperation)?;
        if payload.len() > 1_048_576 {
            return Err(Code::BatchLimitExceeded.into());
        }
        Ok(Self {
            workspace: ctx.workspace_id.clone(),
            actor: actor_key(&ctx.actor)?,
            digest: Sha256::digest(payload).into(),
            expires,
        })
    }

    // Use the same typed request digest as receipt replay, including the API
    // version, request ID and profile generation. Serializing the entire policy
    // also covers new permission fields when the host gains capabilities.
    pub(super) fn preview_token(
        &self,
        ctx: &ExecutionContext,
        counter: i64,
        now: DateTime<FixedOffset>,
    ) -> Result<String> {
        let bytes = serde_json::to_vec(&(
            "horizons.preview.v1",
            self.digest,
            &self.workspace,
            &self.actor,
            &ctx.timezone,
            ctx.policy,
            counter,
            now.date_naive(),
            now.offset().local_minus_utc(),
        ))
        .map_err(|_| Code::InvalidOperation)?;
        use std::fmt::Write;
        let mut token = String::from("pv1_");
        for byte in Sha256::digest(bytes) {
            write!(token, "{byte:02x}").expect("writing to a String cannot fail");
        }
        Ok(token)
    }

    pub(super) fn replay(
        &self,
        c: &Connection,
        ctx: &ExecutionContext,
        request: &MutationRequest,
    ) -> Result<Option<MutationResult>> {
        let row=c.query_row("SELECT digest,metadata,undone FROM mutation_receipts WHERE workspace=?1 AND actor=?2 AND request_id=?3 AND generation=?4",
            params![self.workspace,self.actor,request.request_id,request.generation],
            |r|Ok((r.get::<_,Vec<u8>>(0)?,r.get::<_,String>(1)?,r.get::<_,bool>(2)?))).optional()?;
        let Some((digest, metadata, undone)) = row else {
            return Ok(None);
        };
        if digest != self.digest {
            return Err(Code::IdempotencyConflict.into());
        }
        let Metadata {
            mut changes,
            inherited_project,
            inherited_parent,
        } = serde_json::from_str(&metadata).map_err(|_| Code::StorageError)?;
        if (inherited_project && !ctx.policy.allow_assign)
            || (inherited_parent && !ctx.policy.allow_reparent)
            || (changes.operations.iter().any(|r| r.occurrence.is_some())
                && !(ctx.policy.allow_create && ctx.policy.allow_schedule))
        {
            return Err(Code::PermissionDenied.into());
        }
        // A former recipient may no longer have access to an affected task.
        // Never repeat the mutation just because its receipt is no longer visible.
        let projects = queries::projects(c)?;
        let items = queries::query_items(c, None, false)?;
        for result in &mut changes.operations {
            let op = request
                .operations
                .get(result.operation_index)
                .ok_or(Code::StorageError)?;
            if let Operation::CreateTask { reference, .. } = op {
                result.reference.clone_from(reference);
            }
            // What an operation deleted is not there to be seen any more.
            let deleted = matches!(
                op,
                Operation::DeleteTask { .. } | Operation::DeleteProject { .. }
            );
            if let Some(board) = op.board()
                && !deleted
                && !projects
                    .iter()
                    .any(|p| p.id == board.id.0 && ctx.policy.can_see(p))
            {
                return Err(Code::PermissionDenied.into());
            }
            for id in [result.task_id, result.occurrence].into_iter().flatten() {
                match items.iter().find(|item| item.id == id.0) {
                    Some(item) if ctx.policy.visible(item, &projects) => {
                        ctx.policy
                            .check_relationships(op, Some(item), &items, &projects, false)
                            .map_err(|_| Code::PermissionDenied)?;
                    }
                    None if undone || deleted => {}
                    _ => return Err(Code::PermissionDenied.into()),
                }
            }
        }
        Ok(Some(MutationResult {
            api_version: 1,
            status: if undone {
                Status::Undone
            } else {
                Status::AlreadyApplied
            },
            change_set: changes,
            replayed: true,
        }))
    }

    pub(super) fn record(
        &self,
        c: &Connection,
        request: &MutationRequest,
        changes: &ChangeSet,
        now: i64,
    ) -> Result<()> {
        // References are caller-controlled text. Reconstruct from the matching
        // request on retry rather than persisting them in the ledger.
        let mut changes = changes.clone();
        for op in &mut changes.operations {
            op.reference = None;
        }
        let mut metadata = Metadata {
            changes,
            inherited_project: false,
            inherited_parent: false,
        };
        for id in metadata
            .changes
            .operations
            .iter()
            .filter_map(|op| op.occurrence)
        {
            let (board, parent): (bool, bool) = c.query_row(
                "SELECT project IS NOT NULL, parent IS NOT NULL FROM placements WHERE item=?1",
                [id.0],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            metadata.inherited_project |= board;
            metadata.inherited_parent |= parent;
        }
        let change_id = &metadata.changes.id;
        let metadata = serde_json::to_string(&metadata).map_err(|_| Code::StorageError)?;
        c.execute("DELETE FROM mutation_receipts WHERE expires<=?1", [now])?;
        c.execute("INSERT INTO mutation_receipts(workspace,actor,request_id,digest,generation,change_id,metadata,expires)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8)", params![self.workspace,self.actor,request.request_id,self.digest.as_slice(),request.generation,change_id,metadata,self.expires])?;
        Ok(())
    }
}
