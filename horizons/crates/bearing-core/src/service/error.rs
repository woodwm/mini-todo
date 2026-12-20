use super::{ProjectId, TaskId};
use serde::Serialize;
use std::fmt;

pub type Result<T> = std::result::Result<T, ServiceError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceError {
    TaskNotFound(TaskId),
    ProjectNotFound(ProjectId),
    InvalidId,
    InvalidDateRange,
    InvalidFilter,
    InvalidPagination,
    PermissionDenied,
    StorageError,
    InvalidBudget,
}

#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    pub code: &'static str,
    pub message: &'static str,
    pub retryable: bool,
}

impl ServiceError {
    pub fn response(self) -> ErrorResponse {
        let (code, message) = match self {
            Self::TaskNotFound(_) => ("task_not_found", "Task not found."),
            Self::ProjectNotFound(_) => ("project_not_found", "Project not found."),
            Self::InvalidId => ("invalid_id", "Invalid identifier."),
            Self::InvalidDateRange => ("invalid_date_range", "Invalid date range."),
            Self::InvalidFilter => ("invalid_filter", "Invalid filter."),
            Self::InvalidPagination => {
                ("invalid_pagination", "Page size must be between 1 and 100.")
            }
            Self::PermissionDenied => ("permission_denied", "Access denied."),
            Self::StorageError => ("storage_error", "Unable to read the planner."),
            Self::InvalidBudget => ("invalid_budget", "Invalid context budget."),
        };
        ErrorResponse {
            code,
            message,
            retryable: false,
        }
    }
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.response().message)
    }
}
impl std::error::Error for ServiceError {}

/// Versioned wire format for adapters. Rust callers can use Result directly.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Response<T> {
    Success {
        api_version: u8,
        data: T,
    },
    Failure {
        api_version: u8,
        error: ErrorResponse,
    },
}
impl<T> From<Result<T>> for Response<T> {
    fn from(result: Result<T>) -> Self {
        match result {
            Ok(data) => Self::Success {
                api_version: 1,
                data,
            },
            Err(e) => Self::Failure {
                api_version: 1,
                error: e.response(),
            },
        }
    }
}
