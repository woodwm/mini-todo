pub(crate) mod migrations;
mod mutations;
pub(crate) mod queries;
pub mod recovery;
pub(crate) mod revisions;

#[cfg(test)]
mod board_tests;
#[cfg(test)]
mod tests;

pub use migrations::open;
pub use mutations::{Saved, autosave, commit, commit_for_board};
pub(crate) use mutations::{execute_in, execute_in_observing, resolve_assignment};
pub(crate) use queries::read_items;
pub use queries::{load, load_period_notes, load_projects, read_snapshot};
use std::path::{Path, PathBuf};

pub fn profile(base: &Path, demo: bool) -> PathBuf {
    base.join("Horizons")
        .join(if demo { "Demo" } else { "Personal" })
}
