mod migrations;
mod mutations;
mod profile;
pub(crate) mod queries;
pub mod recovery;
pub(crate) mod revisions;

#[cfg(test)]
mod board_tests;
#[cfg(test)]
mod tests;

pub use migrations::VERSION as SCHEMA_VERSION;
pub use profile::{ProfileError, open_existing_profile, open_profile};

pub(crate) use mutations::{
    Given, apply_inverse, execute_in_observing, persist_document, resolve_assignment,
};
pub use mutations::{Saved, autosave, commit};
pub(crate) use queries::read_items;
pub use queries::{load, load_period_notes, load_projects, read_snapshot};
use std::path::{Path, PathBuf};

/// Compatibility entry point. Use [open_profile] to distinguish lock contention.
pub fn open(
    dir: &Path,
    demo: bool,
    date: chrono::NaiveDate,
) -> Result<mini_todo_core::Database, String> {
    open_profile(dir, demo, date).map_err(|error| error.to_string())
}

pub fn profile(base: &Path, demo: bool) -> PathBuf {
    base.join("Bearing")
        .join(if demo { "Demo" } else { "Personal" })
}
