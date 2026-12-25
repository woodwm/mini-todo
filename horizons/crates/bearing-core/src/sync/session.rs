//! Notice when two profiles are copies of the same file.
//!
//! A copied file carries the identity of the original. Edits by both would then
//! look like the work of one device, and one of two notes could be lost. Each
//! sync therefore spends a one-time token. Only one of the copies can hold the
//! current one, so the other learns that it needs an identity of its own.
use super::{Error, Result, ready, schema};
use mini_todo_core::Database;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

/// Sent with each sync, before any local edit is recorded under this identity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub copy: String,
    /// The token from the last completed sync.
    token: Option<String>,
    /// Its replacement, new for every attempt. One chosen in advance would be
    /// copied along with the file, and both copies would be accepted.
    next: String,
}

pub fn session(db: &Database) -> Result<Session> {
    db.with_transaction(|tx| {
        ready(tx)?;
        Ok(tx.query_row(
            "SELECT copy,token,lower(hex(randomblob(16))) FROM sync_state",
            [],
            |r| {
                Ok(Session {
                    copy: r.get(0)?,
                    token: r.get(1)?,
                    next: r.get(2)?,
                })
            },
        )?)
    })
}

/// On the server: accept a copy, or report that its token was already spent.
/// That also happens when the last reply was lost. The device then continues
/// under a new identity, which costs one full transfer and loses nothing.
pub fn admit(db: &Database, session: &Session) -> Result<()> {
    db.with_transaction(|tx| {
        ready(tx)?;
        let known: Option<String> = tx
            .query_row(
                "SELECT token FROM sync_tokens WHERE copy=?1",
                [&session.copy],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(known) = known
            && Some(known) != session.token
        {
            return Err(Error::Duplicate);
        }
        tx.execute(
            "INSERT INTO sync_tokens VALUES(?1,?2)
             ON CONFLICT(copy) DO UPDATE SET token=excluded.token",
            (&session.copy, &session.next),
        )?;
        Ok(())
    })
}

/// The server accepted this session.
pub fn confirm(db: &Database, session: &Session) -> Result<()> {
    db.with_transaction(|tx| {
        ready(tx)?;
        tx.execute(
            "UPDATE sync_state SET token=?2 WHERE copy=?1",
            (&session.copy, &session.next),
        )?;
        Ok(())
    })
}

/// Become a separate device. Edits not yet recorded will carry the new name.
pub fn new_identity(db: &Database) -> Result<()> {
    db.with_transaction(|tx| {
        if !schema::installed(tx)? {
            return Err(Error::NotEnabled);
        }
        tx.execute(
            "UPDATE sync_state SET device=lower(hex(randomblob(8))),
             copy=lower(hex(randomblob(16))),token=NULL",
            [],
        )?;
        Ok(())
    })
}
