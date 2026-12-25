//! What a device and the server say to each other, as JSON over HTTP.
use super::{Cursors, Message, Session};
use serde::{Deserialize, Serialize};

/// Reply to `GET /v1/status`, before a device joins.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Status {
    pub protocol: u32,
    /// Stays the same for as long as the server keeps its data directory.
    pub server: String,
    /// The first device to join an empty server fills it.
    pub empty: bool,
}

/// `POST /v1/hello` starts every sync. The server answers 409 if another copy
/// of the same profile has synced since.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hello {
    pub protocol: u32,
    pub session: Session,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Welcome {
    pub server: String,
    /// What the server has read, so that the device sends only the rest.
    pub cursors: Cursors,
    pub copy: String,
}

/// `POST /v1/exchange` answers with a [`Message`] for the device.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Exchange {
    pub cursors: Cursors,
    pub message: Message,
}
