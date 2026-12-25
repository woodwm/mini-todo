//! The owner of an open Horizons profile. Clones and services share the
//! original database connection and keep its exclusive profile lock alive.
mod error;
#[cfg(feature = "test-support")]
mod fixtures;
mod sync;
#[cfg(test)]
mod tests;

pub use crate::store::{Saved, recovery::ProfileSnapshot};
use crate::{
    application::{
        Commands, Committed, PreparedCommand,
        document::{DocumentSave, DocumentSession},
    },
    domain::{Change, Item, Placement, Project},
    mutation::{Clock, ExecutionContext, MutationService},
    service::{AccessPolicy, HorizonsService, QueryContext},
    store::{self, recovery},
};
use chrono::NaiveDate;
pub use error::{ErrorKind, WorkspaceError};
use mini_todo_core::{Database, db::paths};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};
pub use sync::Refreshed;

pub type Result<T> = std::result::Result<T, WorkspaceError>;

#[derive(Clone)]
pub struct Workspace {
    db: Arc<Database>,
}

impl Workspace {
    pub fn open(dir: &Path, demo: bool, date: NaiveDate) -> Result<Self> {
        Ok(Self {
            db: Arc::new(store::open_profile(dir, demo, date)?),
        })
    }

    /// Missing profiles are not created. Only a busy profile owner should
    /// trigger the CLI's IPC fallback.
    pub fn open_existing(dir: &Path, date: NaiveDate) -> Result<Option<Self>> {
        Ok(store::open_existing_profile(dir, date)?.map(|db| Self { db: Arc::new(db) }))
    }

    pub fn profile(base: &Path, demo: bool) -> PathBuf {
        store::profile(base, demo)
    }
    pub fn set_app_data_dir(dir: PathBuf) -> Result<()> {
        paths::set_app_data_dir(dir).map_err(WorkspaceError::storage)
    }
    pub fn app_data_dir() -> PathBuf {
        paths::app_data_dir()
    }
    pub fn directory(&self) -> Result<PathBuf> {
        recovery::directory(&self.db).map_err(WorkspaceError::storage)
    }
    pub fn new_id() -> i64 {
        mini_todo_core::ids::new_id()
    }
    pub fn schema_version_at_open(&self) -> i32 {
        self.db.schema_version_at_open()
    }
    pub fn generation(&self) -> Result<String> {
        Ok(self.db.with_connection(store::revisions::generation)?)
    }
    pub fn queries(&self, query: QueryContext, policy: AccessPolicy) -> HorizonsService {
        HorizonsService::new(self.db.clone(), query, policy)
    }
    pub fn mutations(&self, context: ExecutionContext, clock: Arc<dyn Clock>) -> MutationService {
        MutationService::new(self.db.clone(), context, clock)
    }
    pub fn read_snapshot(&self, include_notes: bool) -> Result<(Vec<Item>, Vec<Project>)> {
        Ok(store::read_snapshot(&self.db, include_notes)?)
    }
    pub fn load(&self) -> Result<Vec<Item>> {
        Ok(store::load(&self.db)?)
    }
    pub fn load_projects(&self) -> Result<Vec<Project>> {
        Ok(store::load_projects(&self.db)?)
    }
    pub fn load_period_notes(&self) -> Result<HashMap<Placement, String>> {
        Ok(store::load_period_notes(&self.db)?)
    }
    pub fn execute(&self, command: PreparedCommand) -> Result<Committed> {
        Ok(command.execute(&self.db)?)
    }
    pub fn commit(&self, change: Change) -> Result<Saved> {
        Ok(store::commit(&self.db, change)?)
    }
    pub fn autosave(&self, id: i64, title: &str, notes: &str, tags: &str) -> Result<()> {
        Ok(store::autosave(&self.db, id, title, notes, tags)?)
    }
    pub fn persist(&self, save: &DocumentSave) -> Result<()> {
        save.persist(&self.db)
            .as_ref()
            .map(|_| ())
            .map_err(WorkspaceError::storage)
    }
    pub fn finish_document(
        &self,
        session: &mut DocumentSession,
        save: &DocumentSave,
        commands: &mut Commands,
        items: &mut [Item],
        at: chrono::NaiveDateTime,
    ) -> Result<()> {
        session
            .finish(save, &self.db, commands, items, at)
            .map_err(WorkspaceError::storage)
    }
    // Include trashed tasks so restore retains their reminders.
    pub(crate) fn reminder_lineage(&self) -> Result<HashMap<i64, Option<i64>>> {
        Ok(self.db.with_connection(|c| {
            c.prepare("SELECT item, previous FROM placements")?
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect()
        })?)
    }

    pub fn preference(&self, key: &str) -> Option<String> {
        recovery::preference(&self.db, key)
    }
    pub fn set(&self, key: &str, value: &str) -> Result<()> {
        Ok(recovery::set(&self.db, key, value)?)
    }
    pub fn trash(&self) -> Result<Vec<(i64, String)>> {
        Ok(recovery::trash(&self.db)?)
    }
    pub fn snapshots(&self) -> Result<Vec<PathBuf>> {
        recovery::snapshots(&self.db).map_err(WorkspaceError::storage)
    }
    pub fn snapshot(&self, kind: &str) -> Result<PathBuf> {
        recovery::snapshot(&self.db, kind).map_err(WorkspaceError::storage)
    }
    pub fn daily(&self) -> Result<()> {
        recovery::daily(&self.db).map_err(WorkspaceError::storage)
    }
    pub fn export(&self) -> Result<PathBuf> {
        recovery::export(&self.db).map_err(WorkspaceError::storage)
    }
    /// Returns only after replacement commits. Do not repeat on reload failure.
    pub fn restore(&self, path: &Path) -> Result<()> {
        recovery::restore(&self.db, path).map_err(WorkspaceError::storage)
    }
    pub fn reload(&self) -> Result<ProfileSnapshot> {
        recovery::reload(&self.db).map_err(WorkspaceError::recovery)
    }
}
