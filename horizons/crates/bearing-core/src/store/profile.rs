//! Exclusive profile ownership for cooperating Horizons processes.
use chrono::NaiveDate;
use mini_todo_core::Database;
use std::{
    error::Error,
    fmt,
    fs::{self, OpenOptions, TryLockError},
    io,
    path::Path,
};

const LOCK_FILE: &str = ".horizons.lock";

#[derive(Debug)]
pub enum ProfileError {
    Busy,
    Io(io::Error),
    Open(String),
}

impl ProfileError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Busy => "profile_busy",
            Self::Io(_) | Self::Open(_) => "storage_error",
        }
    }
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => f.write_str(
                "This Horizons profile is already in use. Close the other instance and try again.",
            ),
            Self::Io(error) => write!(f, "Could not lock the Horizons profile. {error}"),
            Self::Open(message) => f.write_str(message),
        }
    }
}

impl Error for ProfileError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

/// Acquire ownership before even probing the database schema. The database
/// owns the locked handle until its connection closes. Never unlink the file:
/// a competing opener could otherwise lock a different inode at the same path.
pub fn open_profile(dir: &Path, demo: bool, date: NaiveDate) -> Result<Database, ProfileError> {
    // Keep new profiles private even under a group-writable umask. Existing
    // profile permissions remain the user's choice.
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .recursive(true)
        .create(dir)
        .map_err(ProfileError::Io)?;
    let file = lock(dir)?;
    super::migrations::open(dir, demo, date, file).map_err(ProfileError::Open)
}

/// Open only profiles initialized by Horizons. Probe under ownership before
/// running shared migrations, so an empty or unrelated SQLite file stays intact.
pub fn open_existing_profile(
    dir: &Path,
    date: NaiveDate,
) -> Result<Option<Database>, ProfileError> {
    if !dir.try_exists().map_err(ProfileError::Io)? {
        return Ok(None);
    }
    let file = lock(dir)?;
    let path = dir.join("data.db");
    if !path.try_exists().map_err(ProfileError::Io)?
        || super::migrations::profile_version(&path).map_err(ProfileError::Open)? == 0
    {
        return Ok(None);
    }
    super::migrations::open(dir, false, date, file)
        .map(Some)
        .map_err(ProfileError::Open)
}

fn lock(dir: &Path) -> Result<fs::File, ProfileError> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(LOCK_FILE))
        .map_err(ProfileError::Io)?;
    file.try_lock().map_err(|error| match error {
        TryLockError::WouldBlock => ProfileError::Busy,
        TryLockError::Error(error) => ProfileError::Io(error),
    })?;
    Ok(file)
}

// A broken symlink must not be treated as an absent directory.
fn directory_exists(path: &Path) -> Result<bool, ProfileError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err(ProfileError::Open(
            "Expected a profile directory, found a file or link.".into(),
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(ProfileError::Io(e)),
    }
}

pub(crate) fn migrate_profiles(base: &Path) -> Result<(), ProfileError> {
    let old = base.join("Horizons");
    let new = base.join("Bearing");
    if !directory_exists(&old)? {
        return Ok(());
    }
    if directory_exists(&new)? {
        return Err(ProfileError::Open("Both Horizons and Bearing data folders exist. Resolve the conflict before opening a profile.".into()));
    }
    // Keep every profile locked through the rename, including profiles other
    // than the one being opened. Never move an unrecognized database.
    let mut guards = Vec::new();
    let mut recognized = false;
    for name in ["Personal", "Demo", "BoardDemo"] {
        let dir = old.join(name);
        if !directory_exists(&dir)? {
            continue;
        }
        guards.push(lock(&dir)?);
        let db = dir.join("data.db");
        if db.try_exists().map_err(ProfileError::Io)? {
            if !fs::symlink_metadata(&db)
                .map_err(ProfileError::Io)?
                .is_file()
                || super::migrations::profile_version(&db).map_err(ProfileError::Open)? == 0
            {
                return Err(ProfileError::Open(
                    "Unrecognized Horizons database. Migration stopped.".into(),
                ));
            }
            recognized = true;
        }
    }
    if !recognized {
        return Err(ProfileError::Open(
            "No initialized profile found in Horizons. Migration stopped.".into(),
        ));
    }
    // One same-volume operation preserves snapshots, settings and SQLite sidecars.
    #[cfg(any(target_vendor = "apple", target_os = "linux"))]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        renameat_with(CWD, &old, CWD, &new, RenameFlags::NOREPLACE)
            .map_err(|e| ProfileError::Io(e.into()))?;
    }
    #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
    fs::rename(old, new).map_err(ProfileError::Io)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2028, 2, 29).unwrap()
    }

    #[test]
    fn contention_precedes_database_creation_and_leaves_lock_file_intact() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join(LOCK_FILE);
        fs::write(&lock, "existing").unwrap();
        let owner = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&lock)
            .unwrap();
        owner.try_lock().unwrap();
        let error = open_profile(dir.path(), true, day()).err().unwrap();
        assert!(matches!(error, ProfileError::Busy));
        assert_eq!(error.code(), "profile_busy");
        assert!(!error.to_string().contains(dir.path().to_str().unwrap()));
        assert!(!dir.path().join("data.db").exists());
        drop(owner);
        let db = open_profile(dir.path(), false, day()).unwrap();
        assert!(matches!(
            open_profile(dir.path(), false, day()),
            Err(ProfileError::Busy)
        ));
        drop(db);
        assert_eq!(fs::read_to_string(lock).unwrap(), "existing");
        open_profile(dir.path(), false, day()).unwrap();
    }

    #[test]
    fn failed_database_open_releases_the_handle() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.db");
        fs::write(&path, "not a database").unwrap();
        let error = open_profile(dir.path(), false, day()).err().unwrap();
        assert!(matches!(error, ProfileError::Open(_)));
        assert_eq!(error.code(), "storage_error");
        assert_eq!(fs::read_to_string(&path).unwrap(), "not a database");
        fs::remove_file(path).unwrap();
        open_profile(dir.path(), false, day()).unwrap();
    }

    #[test]
    fn unavailable_lock_does_not_fall_back_to_unlocked_open() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(LOCK_FILE)).unwrap();
        let error = open_profile(dir.path(), false, day()).err().unwrap();
        assert!(matches!(error, ProfileError::Io(_)));
        assert_eq!(error.code(), "storage_error");
        assert!(error.source().is_some());
        assert!(!dir.path().join("data.db").exists());
    }
}
