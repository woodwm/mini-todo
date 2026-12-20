use crate::{mutation, service::ServiceError, store::ProfileError};
use std::{error::Error, fmt};

/// Local recovery decisions. Query and mutation adapters retain their more
/// specific v1 errors, including the operation index and field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Validation,
    Storage,
    Conflict,
    Busy,
    Editing,
    Denied,
    /// A write committed, but its replacement view could not be read.
    Recovery,
    /// The transport did not establish whether a write committed.
    OutcomeUnknown,
}

impl ErrorKind {
    pub fn code(self) -> &'static str {
        match self {
            Self::Validation => "invalid_arguments",
            Self::Storage => "storage_error",
            Self::Conflict => "revision_conflict",
            Self::Busy | Self::Recovery => "profile_busy",
            Self::Editing => "desktop_editing",
            Self::Denied => "permission_denied",
            Self::OutcomeUnknown => "outcome_unknown",
        }
    }
}

#[derive(Debug)]
pub struct WorkspaceError {
    kind: ErrorKind,
    cause: Box<dyn Error + Send + Sync>,
}

impl WorkspaceError {
    fn new(kind: ErrorKind, cause: impl Into<Box<dyn Error + Send + Sync>>) -> Self {
        Self {
            kind,
            cause: cause.into(),
        }
    }

    pub fn storage(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Storage, message.into())
    }

    pub fn recovery(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Recovery, message.into())
    }

    pub fn kind(&self) -> ErrorKind {
        self.kind
    }
    pub fn code(&self) -> &'static str {
        self.kind.code()
    }
}

impl fmt::Display for WorkspaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}

impl Error for WorkspaceError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(self.cause.as_ref())
    }
}

impl From<ProfileError> for WorkspaceError {
    fn from(error: ProfileError) -> Self {
        let kind = match error {
            ProfileError::Busy => ErrorKind::Busy,
            _ => ErrorKind::Storage,
        };
        Self::new(kind, error)
    }
}

impl From<rusqlite::Error> for WorkspaceError {
    fn from(error: rusqlite::Error) -> Self {
        use rusqlite::ErrorCode::*;
        let kind = match error.sqlite_error_code() {
            Some(DatabaseBusy | DatabaseLocked) => ErrorKind::Busy,
            Some(ConstraintViolation) => ErrorKind::Conflict,
            _ => match error {
                rusqlite::Error::QueryReturnedNoRows => ErrorKind::Conflict,
                rusqlite::Error::InvalidQuery => ErrorKind::Validation,
                _ => ErrorKind::Storage,
            },
        };
        Self::new(kind, error)
    }
}

impl From<mutation::Code> for ErrorKind {
    fn from(code: mutation::Code) -> Self {
        use mutation::Code::*;
        match code {
            PermissionDenied => Self::Denied,
            RevisionConflict
            | IdempotencyConflict
            | UndoConflict
            | PreviewStale
            | ProfileGenerationChanged => Self::Conflict,
            ProfileBusy => Self::Busy,
            StorageError => Self::Storage,
            _ => Self::Validation,
        }
    }
}

impl From<ServiceError> for ErrorKind {
    fn from(error: ServiceError) -> Self {
        match error {
            ServiceError::PermissionDenied => Self::Denied,
            ServiceError::StorageError => Self::Storage,
            _ => Self::Validation,
        }
    }
}
