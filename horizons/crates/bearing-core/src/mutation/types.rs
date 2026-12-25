use super::MutationPolicy;
use crate::service::{ProjectId, TaskId};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ActorKind {
    DesktopUser,
    WebUser,
    Cli,
    AiAgent,
    Automation,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Actor {
    pub id: String,
    pub kind: ActorKind,
}

/// Trusted host configuration, never deserialized from caller input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionContext {
    pub workspace_id: String,
    pub actor: Actor,
    pub policy: MutationPolicy,
    pub timezone: String,
}

/// What a client that works without a connection decided when the person made
/// the edit, which can be long before the request arrives.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    /// Milliseconds since 1970. Sync compares it with edits made elsewhere.
    pub at: i64,
    /// The person's day, which is when a completed task counts as completed.
    pub day: NaiveDate,
    /// The ID that the client already uses for the task or board that the
    /// request creates.
    pub id: Option<TaskId>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OperationResult {
    pub operation_index: usize,
    pub changed: bool,
    /// Absent if the operation is about a board.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<TaskId>,
    /// The board that the operation created, changed or deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    /// Revisions immediately around this operation. A later step in the same
    /// request can advance the revision again, e.g. by attaching a child.
    pub before_revision: Option<String>,
    pub after_revision: String,
    pub occurrence_revision: Option<String>,
    pub created: bool,
    pub occurrence: Option<TaskId>,
    pub reference: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChangeSet {
    pub id: String,
    pub workspace_id: String,
    pub actor: Actor,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub operations: Vec<OperationResult>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Applied,
    Unchanged,
    AlreadyApplied,
    Undone,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MutationResult {
    pub api_version: u8,
    pub status: Status,
    pub change_set: ChangeSet,
    pub replayed: bool,
}
