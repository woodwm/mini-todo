use serde::Serialize;
use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Serialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    PermissionDenied,
    TaskNotFound,
    ProjectNotFound,
    InvalidId,
    InvalidOperation,
    InvalidSchedule,
    InvalidParent,
    InvalidReference,
    InvalidPatch,
    RevisionConflict,
    IdempotencyConflict,
    RequestExpired,
    BatchLimitExceeded,
    PreviewStale,
    UndoConflict,
    ProfileGenerationChanged,
    ProfileBusy,
    StorageError,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub struct Error {
    pub code: Code,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<&'static str>,
    pub message: &'static str,
    pub retryable: bool,
}
impl Error {
    pub fn new(code: Code) -> Self {
        let message = match code {
            Code::PermissionDenied => "Access denied.",
            Code::TaskNotFound => "Task unavailable.",
            Code::ProjectNotFound => "Project or column unavailable.",
            Code::InvalidId => "Invalid identifier.",
            Code::InvalidOperation => "Unsupported operation or request format.",
            Code::InvalidSchedule => "Invalid placement, time block or recurrence.",
            Code::InvalidParent => "Invalid parent relationship.",
            Code::InvalidReference => "Unknown or duplicate temporary reference.",
            Code::InvalidPatch => "Invalid field update.",
            Code::RevisionConflict => "Record changed. Read it again.",
            Code::IdempotencyConflict => "Request ID was used with different content.",
            Code::RequestExpired => "Request timestamp is outside the retry window.",
            Code::BatchLimitExceeded => "Request exceeds the allowed size.",
            Code::PreviewStale => "Generate a fresh preview.",
            Code::UndoConflict => "Change can no longer be reversed safely.",
            Code::ProfileGenerationChanged => "Profile changed. Refresh before editing.",
            Code::ProfileBusy => "Profile is busy. Retry the same request.",
            Code::StorageError => "Storage operation failed.",
        };
        Self {
            code,
            operation_index: None,
            field: None,
            message,
            retryable: code == Code::ProfileBusy,
        }
    }
    pub fn at(mut self, index: usize) -> Self {
        self.operation_index = Some(index);
        self
    }
    pub fn field(mut self, name: &'static str) -> Self {
        self.field = Some(name);
        self
    }
}
impl From<Code> for Error {
    fn from(c: Code) -> Self {
        Self::new(c)
    }
}
impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        use rusqlite::ErrorCode::*;
        match error.sqlite_error_code() {
            Some(DatabaseBusy | DatabaseLocked) => Code::ProfileBusy,
            _ => Code::StorageError,
        }
        .into()
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message)
    }
}
impl std::error::Error for Error {}

#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    pub api_version: u8,
    pub error: Error,
}

impl From<Error> for ErrorResponse {
    fn from(error: Error) -> Self {
        Self {
            api_version: 1,
            error,
        }
    }
}
