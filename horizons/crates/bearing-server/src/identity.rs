//! The server's ID and the key that devices must present.
use crate::Error;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path};

const FILE: &str = "server.json";

#[derive(Serialize, Deserialize)]
pub(crate) struct Identity {
    pub id: String,
    key: String,
}

/// The key to enter on each device.
pub fn key(dir: &Path) -> Result<String, Error> {
    match read(dir)? {
        Some(identity) => Ok(identity.key),
        None => Err(Error(format!(
            "There is no server data in {}. Start the server once to create it.",
            dir.display()
        ))),
    }
}

/// Replace the key, so that no device or browser that had the old one gets in.
/// The planner and the server's ID stay. A running server must be restarted.
pub fn new_key(dir: &Path) -> Result<String, Error> {
    key(dir)?;
    let identity = Identity {
        key: random()?,
        ..read(dir)?.ok_or_else(|| Error("The server data is gone.".into()))?
    };
    // Never leave a half-written file in place of the old one.
    let next = dir.join("server.json.new");
    let _ = fs::remove_file(&next);
    identity
        .write(&next)
        .and_then(|()| fs::rename(&next, dir.join(FILE)))
        .map_err(|e| Error(format!("Could not write to {}. {e}", dir.display())))?;
    Ok(identity.key)
}

fn read(dir: &Path) -> Result<Option<Identity>, Error> {
    let path = dir.join(FILE);
    match fs::read(&path) {
        Ok(data) => serde_json::from_slice(&data)
            .map(Some)
            .map_err(|_| Error(format!("{} is damaged.", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error(format!("Could not read {}. {e}", path.display()))),
    }
}

fn create_folder(dir: &Path) -> std::io::Result<()> {
    let mut folder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    folder.recursive(true).create(dir)
}

impl Identity {
    pub fn open(dir: &Path) -> Result<Self, Error> {
        if let Some(identity) = read(dir)? {
            return Ok(identity);
        }
        // A planner without this file belongs to a desktop. Leave it alone.
        if dir.join("data.db").exists() {
            return Err(Error(format!(
                "{} holds a Bearing profile, not server data. Choose an empty folder.",
                dir.display()
            )));
        }
        let identity = Self {
            id: random()?,
            key: random()?,
        };
        create_folder(dir)
            .and_then(|()| identity.write(&dir.join(FILE)))
            .map_err(|e| Error(format!("Could not write to {}. {e}", dir.display())))?;
        Ok(identity)
    }

    fn write(&self, path: &Path) -> std::io::Result<()> {
        let mut file = fs::OpenOptions::new();
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
        let mut file = file.write(true).create_new(true).open(path)?;
        file.write_all(&serde_json::to_vec(self)?)?;
        file.sync_all()
    }

    /// Compare digests, so that timing says nothing about the key.
    pub fn accepts(&self, key: &str) -> bool {
        Sha256::digest(key) == Sha256::digest(&self.key)
    }

    /// What a signed-in browser presents. The key cannot be derived from it.
    pub fn session(&self) -> String {
        hex::encode(Sha256::digest(format!("bearing web session {}", self.key)))
    }

    pub fn accepts_session(&self, session: &str) -> bool {
        Sha256::digest(session) == Sha256::digest(self.session())
    }
}

fn random() -> Result<String, Error> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|e| Error(e.to_string()))?;
    Ok(hex::encode(bytes))
}
