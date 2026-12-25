//! Horizons planning, persistence and command execution without the desktop UI.
pub mod application;
pub mod domain;
pub mod execution;
pub mod mutation;
pub mod reader;
pub mod reminders;
pub mod service;
pub mod store;
pub mod sync;
pub mod workspace;
pub use workspace::{ErrorKind, Workspace, WorkspaceError};
