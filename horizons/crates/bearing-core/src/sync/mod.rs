//! Merge two copies of a profile that were edited apart.
//!
//! Experimental. The desktop offers it for demo profiles only, and a profile
//! gets the sync tables only from [`enable`] or [`replace`]. This module has no
//! transport: [`changes`] returns a [`Message`] and the other copy passes it to
//! [`receive`]. See `docs/sync.md` for the server and the protocol.
//!
//! Each task, board and period note is a set of fields. Triggers record when a
//! field was edited, whichever part of Bearing wrote it. A field keeps the
//! latest edit. Notes edited apart keep every text until someone edits the
//! result. An edit always supersedes the value its author could see, even when
//! that device's clock is behind.
//!
//! Fields merge independently, so the merged fields can break a rule that spans
//! several of them, such as "no parent loops". [`view`] resolves those cases as
//! a pure function of the fields. The repairs are shown but never recorded as
//! edits, so every copy with the same fields shows the same planner.
mod apply;
mod capture;
mod order;
mod register;
mod schema;
mod session;
#[cfg(test)]
mod tests;
mod view;
pub mod wire;

pub use register::{Change, Kind, Version};
pub(crate) use schema::occurrence_id;
pub use session::{Session, admit, confirm, new_identity, session};

use crate::domain::Placement;
use mini_todo_core::Database;
use register::Book;
use rusqlite::{OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt};

pub const PROTOCOL: u32 = 1;

#[derive(Debug)]
pub enum Error {
    Storage(rusqlite::Error),
    /// The message has a field or value this build cannot read.
    Invalid(String),
    /// Another protocol version. Update the older copy.
    Protocol(u32),
    /// The message starts after changes this copy has not received.
    Gap,
    NotEnabled,
    /// A backup was restored. Call [`rejoin`] before syncing again.
    Restored,
    /// Another profile was copied from this one, or this one from it, and has
    /// synced since. Call [`new_identity`] before recording any more edits.
    Duplicate,
    /// The safety copy failed, so nothing was changed.
    Backup(String),
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(error) => write!(f, "Sync could not use the profile. {error}"),
            Self::Invalid(what) => write!(f, "Sync received an unreadable {what}."),
            Self::Protocol(found) => write!(f, "Sync version {found} is not supported."),
            Self::Gap => f.write_str("Sync is missing earlier changes."),
            Self::NotEnabled => f.write_str("Sync is not enabled for this profile."),
            Self::Restored => f.write_str("Choose how to use the restored backup first."),
            Self::Duplicate => f.write_str("Another copy of this profile has synced."),
            Self::Backup(error) => write!(f, "Could not make a safety backup. {error}"),
        }
    }
}

impl std::error::Error for Error {}

type Result<T> = std::result::Result<T, Error>;

/// How far this copy has read each other copy.
pub type Cursors = BTreeMap<String, i64>;

/// The fields that changed in one copy after a point in its own history.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    protocol: u32,
    /// Identifies the sending copy. Restoring a backup starts a new one.
    copy: String,
    after: i64,
    upto: i64,
    changes: Vec<Change>,
}

impl Message {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
    pub fn len(&self) -> usize {
        self.changes.len()
    }
    /// The copy that sent this.
    pub fn copy(&self) -> &str {
        &self.copy
    }
}

/// What a received message altered on screen.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Received {
    pub tasks: Vec<i64>,
    pub boards: Vec<i64>,
    pub period_notes: Vec<Placement>,
    pub reordered: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restore {
    /// Bring the backup up to date with the other copies.
    CatchUp,
    /// Make the other copies match the backup.
    UseEverywhere,
}

/// Start tracking a profile. Its existing content counts as older than any edit.
pub fn enable(db: &Database) -> Result<()> {
    db.with_transaction(|tx| {
        if !schema::installed(tx)? {
            install(tx)?;
        }
        Ok(())
    })
}

fn install(tx: &Transaction<'_>) -> Result<()> {
    schema::install(tx)?;
    let mut book = Book::load(tx)?;
    capture::all(tx, &mut book, 0)?;
    book.save(tx)
}

/// The server that this profile last joined.
pub fn server(db: &Database) -> Result<Option<String>> {
    db.with_transaction(|tx| {
        if !schema::installed(tx)? {
            return Ok(None);
        }
        Ok(tx.query_row("SELECT server FROM sync_state", [], |r| r.get(0))?)
    })
}

/// Start over with a server that has no planner yet. It gets this one.
pub fn offer(db: &Database, server: &str) -> Result<()> {
    db.with_transaction(|tx| {
        schema::uninstall(tx)?;
        install(tx)?;
        tx.execute("UPDATE sync_state SET server=?1", [server])?;
        Ok(())
    })
}

/// Discard this profile's tasks, boards and period notes and use another
/// copy's instead. The caller makes a backup first. Preferences stay.
pub fn replace(db: &Database, server: &str, message: &Message) -> Result<()> {
    db.with_transaction(|tx| {
        schema::uninstall(tx)?;
        tx.execute_batch(
            "PRAGMA defer_foreign_keys=ON;
             DELETE FROM deleted_links;
             DELETE FROM placements;
             DELETE FROM todos;
             DELETE FROM projects;
             DELETE FROM period_notes;",
        )?;
        // Requests and Undo prepared against the old planner no longer apply.
        crate::store::revisions::rotate(tx)?;
        install(tx)?;
        tx.execute("UPDATE sync_state SET server=?1", [server])?;
        receive_in(tx, message)?;
        Ok(())
    })
}

/// Record the edits that `work` makes at the time when a person made them on a
/// client that had no connection, so that they win or lose as they should.
pub(crate) fn dated<T, E: From<rusqlite::Error>>(
    tx: &Transaction<'_>,
    at: i64,
    work: impl FnOnce() -> std::result::Result<T, E>,
) -> std::result::Result<T, E> {
    if !schema::installed(tx)? {
        return work();
    }
    let clock: Option<i64> = tx.query_row("SELECT clock FROM sync_state", [], |r| r.get(0))?;
    let set = |clock| tx.execute("UPDATE sync_state SET clock=?1", [clock]);
    set(Some(at.min(schema::now(tx)?)))?;
    // A failure rolls the transaction back, and the clock with it.
    let result = work()?;
    set(clock)?;
    Ok(result)
}

/// When each field of a task or board was last edited, in milliseconds since
/// 1970. A recent edit of any column counts for the field `columns`.
pub fn edited(db: &Database, kind: Kind, id: i64) -> Result<BTreeMap<String, i64>> {
    db.with_transaction(|tx| {
        let mut times = BTreeMap::new();
        if !schema::installed(tx)? {
            return Ok(times);
        }
        let mut query = tx.prepare(
            "SELECT field,at FROM sync_dirty WHERE kind=?1 AND entity=?2
             UNION ALL
             SELECT field,json_extract(value,'$.at') FROM sync_fields,json_each(versions)
             WHERE kind=?1 AND entity=?2",
        )?;
        let mut rows = query.query([kind.name(), &id.to_string()])?;
        while let Some(row) = rows.next()? {
            let at: i64 = row.get(1)?;
            let last = times.entry(row.get(0)?).or_insert(at);
            *last = at.max(*last);
        }
        Ok(times)
    })
}

/// Whether something was edited since the last [`changes`] or [`receive`].
pub fn pending(db: &Database) -> Result<bool> {
    db.with_transaction(|tx| Ok(schema::installed(tx)? && capture::pending(tx)?))
}

/// Whether this copy has nothing to offer: no task, board or note, ever.
pub fn is_empty(db: &Database) -> Result<bool> {
    db.with_transaction(|tx| {
        ready(tx)?;
        Ok(!capture::pending(tx)? && !tx.prepare("SELECT 1 FROM sync_fields")?.exists([])?)
    })
}

/// Accept a message that changes nothing on screen without touching the
/// planner, which may be in use. Returns false if [`receive`] is needed.
pub fn acknowledge(db: &Database, message: &Message) -> Result<bool> {
    db.with_transaction(|tx| {
        ready(tx)?;
        let unsettled: bool =
            tx.query_row("SELECT keep_backup OR stale FROM sync_state", [], |r| {
                r.get(0)
            })?;
        if unsettled || !message.is_empty() {
            return Ok(false);
        }
        check(tx, message)?;
        advance(tx, message)?;
        Ok(true)
    })
}

pub fn cursors(db: &Database) -> Result<Cursors> {
    db.with_transaction(|tx| {
        ready(tx)?;
        Ok(tx
            .prepare("SELECT copy,seq FROM sync_peers")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    })
}

/// Everything that the copy `to`, which has read up to `cursors`, is missing.
pub fn changes(db: &Database, to: &str, cursors: &Cursors) -> Result<Message> {
    db.with_transaction(|tx| {
        ready(tx)?;
        if capture::pending(tx)? {
            let mut book = Book::load(tx)?;
            capture::edits(tx, &mut book)?;
            book.save(tx)?;
            // The edit may end an earlier repair, or need one. That changes the
            // local planner, so it waits for the next `receive`.
            if apply::differs(&book, &view::derive(&book)?)? {
                tx.execute("UPDATE sync_state SET stale=1", [])?;
            }
        }
        let state = |tx: &Transaction<'_>| {
            tx.query_row("SELECT copy,seq,keep_backup FROM sync_state", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
        };
        let (mut copy, mut upto, keep_backup): (String, i64, bool) = state(tx)?;
        if cursors.get(&copy).is_some_and(|read| *read > upto) {
            // This file was put back to an earlier state from outside Bearing.
            // Others remember changes it has lost, so start again as a new copy.
            tx.execute("UPDATE sync_state SET copy=lower(hex(randomblob(16)))", [])?;
            (copy, upto, _) = state(tx)?;
        }
        let after = cursors.get(&copy).copied().unwrap_or(0);
        // A backup that is to replace the others must see their changes first.
        let changes = if keep_backup {
            upto = after;
            Vec::new()
        } else {
            register::since(tx, after, to)?
        };
        Ok(Message {
            protocol: PROTOCOL,
            changes,
            copy,
            after,
            upto,
        })
    })
}

/// Merge a message in one transaction. Receiving it twice is harmless.
pub fn receive(db: &Database, message: &Message) -> Result<Received> {
    db.with_transaction(|tx| receive_in(tx, message))
}

fn receive_in(tx: &Transaction<'_>, message: &Message) -> Result<Received> {
    ready(tx)?;
    check(tx, message)?;
    let (keep_backup, stale): (bool, bool) =
        tx.query_row("SELECT keep_backup,stale FROM sync_state", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let mut received = Received::default();
    if !message.changes.is_empty() || keep_backup || stale || capture::pending(tx)? {
        let mut book = Book::load(tx)?;
        // Date local edits before the merge, against what their author saw.
        let edited = capture::pending(tx)?;
        capture::edits(tx, &mut book)?;
        let merged = book.merge(&message.changes, &message.copy)?;
        if keep_backup {
            // Pretend the merged planner was shown, then record every
            // difference in the restored profile as an edit made now.
            let view = view::derive(&book)?;
            view.mark_shown(&mut book);
            let now = schema::now(tx)?;
            capture::all(tx, &mut book, now)?;
        }
        // A local edit can end an earlier repair, for example by freeing a
        // board name, so it needs the same treatment as a received one.
        if merged || edited || stale || keep_backup {
            let view = view::derive(&book)?;
            received = apply::write(tx, &book, &view)?;
            view.mark_shown(&mut book);
        }
        book.save(tx)?;
        tx.execute("UPDATE sync_state SET keep_backup=0,stale=0", [])?;
    }
    advance(tx, message)?;
    Ok(received)
}

fn check(tx: &Transaction<'_>, message: &Message) -> Result<()> {
    if message.protocol != PROTOCOL {
        return Err(Error::Protocol(message.protocol));
    }
    let read = tx
        .query_row(
            "SELECT seq FROM sync_peers WHERE copy=?1",
            [&message.copy],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        .unwrap_or(0);
    if message.after > read {
        return Err(Error::Gap);
    }
    Ok(())
}

fn advance(tx: &Transaction<'_>, message: &Message) -> Result<()> {
    tx.execute(
        "INSERT INTO sync_peers VALUES(?1,?2)
         ON CONFLICT(copy) DO UPDATE SET seq=max(seq,excluded.seq)",
        (&message.copy, message.upto),
    )?;
    Ok(())
}

/// Continue after a restore. Either way this becomes a new copy, because the
/// others may have read changes that the backup does not contain.
pub fn rejoin(db: &Database, choice: Restore) -> Result<()> {
    db.with_transaction(|tx| {
        if !schema::installed(tx)? {
            return Err(Error::NotEnabled);
        }
        tx.execute(
            "UPDATE sync_state SET device=lower(hex(randomblob(8))),
             copy=lower(hex(randomblob(16))),token=NULL,keep_backup=?1,
             generation=(SELECT generation FROM workspace_metadata WHERE id=1)",
            [choice == Restore::UseEverywhere],
        )?;
        Ok(())
    })
}

fn ready(tx: &Transaction<'_>) -> Result<()> {
    if !schema::installed(tx)? {
        return Err(Error::NotEnabled);
    }
    let same: bool = tx.query_row(
        "SELECT s.generation=w.generation FROM sync_state s, workspace_metadata w",
        [],
        |r| r.get(0),
    )?;
    if same { Ok(()) } else { Err(Error::Restored) }
}
