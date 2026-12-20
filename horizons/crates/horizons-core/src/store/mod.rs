mod migrations;
mod mutations;
mod queries;
pub mod recovery;

#[cfg(test)]
mod board_tests;
#[cfg(test)]
mod tests;

pub use migrations::open;
pub use mutations::{Saved, autosave, commit, commit_for_board};
pub use queries::{load, load_period_notes, load_projects, read_snapshot};
use std::path::{Path, PathBuf};

pub fn profile(base: &Path, demo: bool) -> PathBuf {
    base.join("Horizons")
        .join(if demo { "Demo" } else { "Personal" })
}
