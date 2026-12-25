//! Typed v1 mutation wire contract. Only the host can supply identity and permissions.
use crate::service::{ApiHorizon, ColumnId, ProjectId, TaskId};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MutationRequest {
    pub api_version: u8,
    /// Unix seconds, a dash and a unique nonce. The timestamp bounds replay lifetime.
    pub request_id: String,
    pub generation: String,
    pub operations: Vec<Operation>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(untagged, deny_unknown_fields)]
pub enum Target {
    Existing {
        id: TaskId,
        expected_revision: String,
    },
    Created {
        temp_ref: String,
    },
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Board {
    pub id: ProjectId,
    pub expected_revision: String,
    pub column_id: Option<ColumnId>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Lane {
    /// A new column has an ID that its board does not use yet.
    pub id: ColumnId,
    pub name: String,
    /// An index into the desktop's column colours. 255 means none.
    pub color: u8,
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Cadence {
    #[default]
    Off,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct When {
    pub horizon: ApiHorizon,
    pub date: Option<NaiveDate>,
    pub end_date: Option<NaiveDate>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub repeat: Option<Cadence>,
}

#[derive(Default, Clone)]
pub enum Patch<T> {
    #[default]
    Unchanged,
    Set(T),
    Clear,
}
impl<T> Patch<T> {
    pub fn unchanged(&self) -> bool {
        matches!(self, Self::Unchanged)
    }
}
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Patch<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Option::<T>::deserialize(d)?.map_or(Self::Clear, Self::Set))
    }
}
impl<T: Serialize> Serialize for Patch<T> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Set(value) => value.serialize(s),
            Self::Clear => s.serialize_none(),
            Self::Unchanged => Err(serde::ser::Error::custom("omit unchanged fields")),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    CreateTask {
        #[serde(rename = "ref")]
        reference: Option<String>,
        title: String,
        schedule: Option<When>,
        parent: Option<Target>,
        project: Option<Board>,
    },
    UpdateTask {
        target: Target,
        #[serde(default, skip_serializing_if = "Patch::unchanged")]
        title: Patch<String>,
        #[serde(default, skip_serializing_if = "Patch::unchanged")]
        notes: Patch<String>,
        #[serde(default)]
        add_tags: Vec<String>,
        #[serde(default)]
        remove_tags: Vec<String>,
    },
    SetCompletion {
        target: Target,
        completed: bool,
    },
    SetPriority {
        target: Target,
        priority: bool,
    },
    SetSchedule {
        target: Target,
        schedule: When,
    },
    SetDeadline {
        target: Target,
        #[serde(deserialize_with = "nullable")]
        deadline: Option<NaiveDate>,
    },
    AssignTask {
        target: Target,
        #[serde(deserialize_with = "nullable")]
        project: Option<Board>,
    },
    SetParent {
        target: Target,
        #[serde(deserialize_with = "nullable")]
        parent: Option<Target>,
    },
    SetRecurrence {
        target: Target,
        repeat: Cadence,
    },
    /// Move a task to the Trash. Its steps become independent.
    DeleteTask {
        target: Target,
    },
    /// Put the target and some tasks around it in this order. They share the
    /// places that they have now, so all other tasks stay where they are.
    OrderTasks {
        target: Target,
        tasks: Vec<TaskId>,
    },
    CreateProject {
        name: String,
        /// An index into the desktop's board icons.
        #[serde(default)]
        style: u8,
        columns: Vec<Lane>,
    },
    RenameProject {
        project: Board,
        name: String,
    },
    /// Replace all columns. Cards of a missing one move to the first column.
    SetColumns {
        project: Board,
        columns: Vec<Lane>,
    },
    /// Its tasks stay, without a board.
    DeleteProject {
        project: Board,
    },
}

// Clearing an assignment, parent or deadline requires explicit null.
fn nullable<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(d)
}

impl Operation {
    pub fn target(&self) -> Option<&Target> {
        match self {
            Self::CreateTask { .. }
            | Self::CreateProject { .. }
            | Self::RenameProject { .. }
            | Self::SetColumns { .. }
            | Self::DeleteProject { .. } => None,
            Self::SetCompletion { target, .. }
            | Self::SetPriority { target, .. }
            | Self::SetSchedule { target, .. }
            | Self::SetDeadline { target, .. }
            | Self::AssignTask { target, .. }
            | Self::SetParent { target, .. }
            | Self::SetRecurrence { target, .. }
            | Self::DeleteTask { target }
            | Self::OrderTasks { target, .. }
            | Self::UpdateTask { target, .. } => Some(target),
        }
    }
    pub fn parent(&self) -> Option<&Target> {
        match self {
            Self::CreateTask { parent, .. } | Self::SetParent { parent, .. } => parent.as_ref(),
            _ => None,
        }
    }
    pub fn board(&self) -> Option<&Board> {
        match self {
            Self::CreateTask { project, .. } | Self::AssignTask { project, .. } => project.as_ref(),
            Self::RenameProject { project, .. }
            | Self::SetColumns { project, .. }
            | Self::DeleteProject { project } => Some(project),
            _ => None,
        }
    }
}
