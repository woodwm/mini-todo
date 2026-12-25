//! Sync operations on an open profile.
use super::Workspace;
use crate::{
    domain::{Item, Placement, Project},
    store,
    sync::{self, Cursors, Error, Message, Received, Restore, Session},
};
use std::collections::{BTreeMap, HashMap};

type Result<T> = std::result::Result<T, Error>;

/// The planner to show after a sync changed it.
pub struct Refreshed {
    pub items: Vec<Item>,
    pub projects: Vec<Project>,
    pub period_notes: HashMap<Placement, String>,
}

impl Workspace {
    /// The server this profile belongs to, if it takes part in sync.
    pub fn sync_server(&self) -> Result<Option<String>> {
        sync::server(&self.db)
    }
    /// Offer this planner to an empty server.
    pub fn sync_offer(&self, server: &str) -> Result<()> {
        sync::offer(&self.db, server)
    }
    /// Use a server's planner in place of this one, after a safety copy.
    pub fn sync_replace(&self, server: &str, message: &Message) -> Result<()> {
        self.snapshot("before sync")
            .map_err(|e| Error::Backup(e.to_string()))?;
        sync::replace(&self.db, server, message)
    }
    /// Whether joining would discard anything: a task, board or period note.
    pub fn has_content(&self) -> Result<bool> {
        Ok(self.db.with_connection(|c| {
            c.query_row(
                "SELECT EXISTS(SELECT 1 FROM placements) OR EXISTS(SELECT 1 FROM projects)
                 OR EXISTS(SELECT 1 FROM period_notes)",
                [],
                |r| r.get(0),
            )
        })?)
    }
    /// Whether this device has edits that the server has not seen.
    pub fn sync_pending(&self) -> Result<bool> {
        sync::pending(&self.db)
    }
    /// When each field of a task or board was last edited, in milliseconds since 1970.
    pub fn sync_edited(&self, kind: sync::Kind, id: i64) -> Result<BTreeMap<String, i64>> {
        sync::edited(&self.db, kind, id)
    }
    pub fn sync_is_empty(&self) -> Result<bool> {
        sync::is_empty(&self.db)
    }
    pub fn sync_session(&self) -> Result<Session> {
        sync::session(&self.db)
    }
    pub fn sync_admit(&self, session: &Session) -> Result<()> {
        sync::admit(&self.db, session)
    }
    pub fn sync_confirm(&self, session: &Session) -> Result<()> {
        sync::confirm(&self.db, session)
    }
    pub fn sync_new_identity(&self) -> Result<()> {
        sync::new_identity(&self.db)
    }
    pub fn sync_cursors(&self) -> Result<Cursors> {
        sync::cursors(&self.db)
    }
    pub fn sync_changes(&self, to: &str, cursors: &Cursors) -> Result<Message> {
        sync::changes(&self.db, to, cursors)
    }
    /// Note a message that has nothing to show. False if it has.
    pub fn sync_acknowledge(&self, message: &Message) -> Result<bool> {
        sync::acknowledge(&self.db, message)
    }
    pub fn sync_receive(&self, message: &Message) -> Result<Received> {
        sync::receive(&self.db, message)
    }
    pub fn sync_rejoin(&self, choice: Restore) -> Result<()> {
        sync::rejoin(&self.db, choice)
    }
    pub fn refreshed(&self) -> super::Result<Refreshed> {
        let (items, projects) = store::read_snapshot(&self.db, true)?;
        Ok(Refreshed {
            items,
            projects,
            period_notes: store::load_period_notes(&self.db)?,
        })
    }
}
