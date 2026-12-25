//! Talks to a personal sync server. Everything here blocks, so call it from a
//! worker thread. A [`round`] never changes the planner on screen.
use bearing_core::{
    Workspace,
    sync::{
        self, Message, PROTOCOL,
        wire::{Exchange, Hello, Status, Welcome},
    },
};
use reqwest::{StatusCode, blocking::Client, redirect::Policy};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::{ErrorKind, Read},
    path::Path,
    time::Duration,
};
use url::{Host, Url};

const FILE: &str = "sync.json";
const LIMIT: u64 = 256 * 1024 * 1024;

/// Where to sync, and the server's key. It stays out of the database, because
/// backups and exports are copied to other places.
#[derive(Clone, PartialEq)]
pub struct Connection {
    url: Url,
    key: String,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    address: String,
    key: String,
}

impl Connection {
    pub fn parse(address: &str, key: &str) -> Result<Self, &'static str> {
        let address = address.trim();
        let key = key.trim();
        if address.is_empty() || key.is_empty() {
            return Err("Enter the server’s address and key.");
        }
        let url = if address.contains("://") {
            Url::parse(address)
        } else {
            Url::parse(&format!("https://{address}"))
        };
        let mut url = url
            .ok()
            .filter(|url| {
                matches!(url.scheme(), "http" | "https")
                    && url.has_host()
                    && url.username().is_empty()
                    && url.password().is_none()
            })
            .ok_or("Enter an address such as https://bearing.example.com.")?;
        if url.scheme() == "http" && !loopback(&url) {
            return Err(
                "Use an https:// address, so that nobody can read your planner on the way.",
            );
        }
        if !key.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err("The key has only letters and digits. Copy it again.");
        }
        url.set_query(None);
        url.set_fragment(None);
        if !url.path().ends_with('/') {
            url.set_path(&format!("{}/", url.path()));
        }
        Ok(Self {
            url,
            key: key.to_owned(),
        })
    }

    /// The server's name, for Settings.
    pub fn name(&self) -> String {
        let host = self.url.host_str().unwrap_or_default();
        match self.url.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_owned(),
        }
    }

    pub fn load(dir: &Path) -> Option<Self> {
        let saved: Saved = serde_json::from_slice(&fs::read(dir.join(FILE)).ok()?).ok()?;
        Self::parse(&saved.address, &saved.key).ok()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        // Temporary files are readable only by their owner.
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        let saved = Saved {
            address: self.url.to_string(),
            key: self.key.clone(),
        };
        serde_json::to_writer(&mut file, &saved)?;
        file.as_file().sync_all()?;
        file.persist(dir.join(FILE))?;
        Ok(())
    }

    pub fn forget(dir: &Path) -> std::io::Result<()> {
        match fs::remove_file(dir.join(FILE)) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    fn request<T: DeserializeOwned>(
        &self,
        path: &str,
        body: Option<Vec<u8>>,
    ) -> Result<T, Failure> {
        let mut client = Client::builder()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(120));
        if loopback(&self.url) {
            client = client.no_proxy();
        }
        let client = client.build().map_err(|_| Failure::Offline)?;
        let url = self.url.join(path).map_err(|_| Failure::Offline)?;
        let request = match body {
            Some(body) => client
                .post(url)
                .header("content-type", "application/json")
                .body(body),
            None => client.get(url),
        };
        let response = request
            .bearer_auth(&self.key)
            .send()
            .map_err(|_| Failure::Offline)?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::UNAUTHORIZED => return Err(Failure::Key),
            StatusCode::UPGRADE_REQUIRED => return Err(Failure::Version),
            StatusCode::CONFLICT => return Err(Failure::Profile(sync::Error::Duplicate)),
            // What a proxy answers while the server behind it is down.
            StatusCode::BAD_GATEWAY
            | StatusCode::SERVICE_UNAVAILABLE
            | StatusCode::GATEWAY_TIMEOUT => return Err(Failure::Offline),
            _ => return Err(Failure::Refused),
        }
        let mut data = Vec::new();
        response
            .take(LIMIT)
            .read_to_end(&mut data)
            .map_err(|_| Failure::Offline)?;
        serde_json::from_slice(&data).map_err(|_| Failure::Refused)
    }

    fn post<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> Result<T, Failure> {
        let body = serde_json::to_vec(body).map_err(|_| Failure::Refused)?;
        self.request(path, Some(body))
    }
}

fn loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

#[derive(Debug)]
pub enum Failure {
    Offline,
    Key,
    Version,
    /// The server answered, but not in a way this app understands.
    Refused,
    /// The address leads to another server than the one this profile joined.
    OtherServer,
    Profile(sync::Error),
}

impl From<sync::Error> for Failure {
    fn from(error: sync::Error) -> Self {
        Self::Profile(error)
    }
}

/// What a server offers to a device that joins.
pub struct Offer {
    pub server: String,
    /// Nothing if no device has synced yet.
    pub planner: Option<Message>,
}

pub fn offer(connection: &Connection) -> Result<Offer, Failure> {
    let status: Status = connection.request("v1/status", None)?;
    if status.protocol != PROTOCOL {
        return Err(Failure::Version);
    }
    let planner = if status.empty {
        None
    } else {
        Some(connection.request("v1/planner", None)?)
    };
    Ok(Offer {
        server: status.server,
        planner,
    })
}

/// Send local edits and fetch the rest. Returns changes that still have to be
/// shown, for the caller to receive when nobody is editing.
pub fn round(db: &Workspace, connection: &Connection) -> Result<Option<Message>, Failure> {
    let welcome = match hello(db, connection) {
        Err(Failure::Profile(sync::Error::Duplicate)) => {
            db.sync_new_identity()?;
            hello(db, connection)?
        }
        result => result?,
    };
    // Edits are recorded only now, under an identity that no copy shares.
    let exchange = Exchange {
        cursors: db.sync_cursors()?,
        message: db.sync_changes(&welcome.copy, &welcome.cursors)?,
    };
    let reply: Message = connection.post("v1/exchange", &exchange)?;
    Ok((!db.sync_acknowledge(&reply)?).then_some(reply))
}

fn hello(db: &Workspace, connection: &Connection) -> Result<Welcome, Failure> {
    let session = db.sync_session()?;
    let hello = Hello {
        protocol: PROTOCOL,
        session,
    };
    let welcome: Welcome = connection.post("v1/hello", &hello)?;
    if db.sync_server()?.as_ref() != Some(&welcome.server) {
        return Err(Failure::OtherServer);
    }
    db.sync_confirm(&hello.session)?;
    Ok(welcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "abc123";

    #[test]
    fn addresses_need_https_except_on_this_computer() {
        let parse = |address| Connection::parse(address, KEY).map(|c| c.url.to_string());
        assert_eq!(
            parse("bearing.example.com").unwrap(),
            "https://bearing.example.com/"
        );
        assert_eq!(
            parse(" https://example.com/sync?x=1#y ").unwrap(),
            "https://example.com/sync/"
        );
        for local in [
            "http://127.0.0.1:7717",
            "http://localhost:7717",
            "http://[::1]:7717",
        ] {
            assert!(parse(local).is_ok(), "{local}");
        }
        for refused in [
            "",
            "http://example.com",
            "http://192.168.1.5:7717",
            "http://localhost.example.com",
            "http://127.0.0.1.example.com",
            "ftp://example.com",
            "https://me:secret@example.com",
            "https://",
        ] {
            assert!(parse(refused).is_err(), "{refused}");
        }
        assert!(Connection::parse("example.com", "two words").is_err());
        assert!(Connection::parse("example.com", " ").is_err());
    }

    #[test]
    fn connections_are_saved_privately_and_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let connection = Connection::parse("http://127.0.0.1:7717", KEY).unwrap();
        assert!(Connection::load(dir.path()).is_none());
        connection.save(dir.path()).unwrap();
        assert!(Connection::load(dir.path()).as_ref() == Some(&connection));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file = dir.path().join(FILE).metadata().unwrap();
            assert_eq!(file.permissions().mode() & 0o077, 0);
        }
        Connection::forget(dir.path()).unwrap();
        Connection::forget(dir.path()).unwrap();
        assert!(Connection::load(dir.path()).is_none());
    }
}
