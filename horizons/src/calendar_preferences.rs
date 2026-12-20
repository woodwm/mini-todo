//! Only selected calendar identifiers persist. Visibility and event data are session state.
#[cfg(all(target_os = "macos", feature = "eventkit"))]
mod native {
    use std::fs;
    use std::io::{self, ErrorKind};
    use std::path::{Path, PathBuf};

    #[cfg(test)]
    thread_local! {
        static PROFILE: tempfile::TempDir = tempfile::tempdir().unwrap();
    }

    fn profile() -> PathBuf {
        // main sets this to the active Horizons profile before opening the board.
        #[cfg(not(test))]
        {
            mini_todo_core::db::paths::app_data_dir()
        }
        #[cfg(test)]
        {
            PROFILE.with(|dir| dir.path().to_owned())
        }
    }

    const FILE: &str = "calendar-selection.json";

    fn read(dir: &Path) -> Vec<String> {
        let Ok(data) = fs::read(dir.join(FILE)) else {
            return Vec::new();
        };
        let mut ids: Vec<String> = serde_json::from_slice(&data).unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        ids.retain(|id| !id.is_empty() && seen.insert(id.clone()));
        ids
    }

    fn write(dir: &Path, selected: &[String]) -> io::Result<()> {
        let path = dir.join(FILE);
        if selected.is_empty() {
            return match fs::remove_file(path) {
                Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
                result => result,
            };
        }
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut temp, selected)?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(())
    }

    pub(crate) fn load(demo: bool) -> Vec<String> {
        if demo { Vec::new() } else { read(&profile()) }
    }

    pub(crate) fn save(demo: bool, selected: &[String]) -> Result<(), String> {
        if demo {
            return Ok(());
        }
        write(&profile(), selected).map_err(|_| {
            if selected.is_empty() {
                "Could not clear saved calendars. Previous choices may return on restart.".into()
            } else {
                "Could not save calendar choices for the next launch.".into()
            }
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn calendar_selection_survives_restart_and_disconnect_forgets_it() {
            let dir = tempfile::tempdir().unwrap();
            let other = tempfile::tempdir().unwrap();
            let ids = vec!["work".to_string(), "personal".to_string()];
            write(dir.path(), &ids).unwrap();
            assert_eq!(read(dir.path()), ids);
            assert!(read(other.path()).is_empty());
            write(dir.path(), &ids[1..]).unwrap();
            assert_eq!(read(dir.path()), ids[1..]);
            write(dir.path(), &[]).unwrap();
            write(dir.path(), &[]).unwrap();
            assert!(read(dir.path()).is_empty());
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        }

        #[test]
        fn demo_cannot_read_or_change_personal_calendars() {
            let ids = vec!["private".to_string()];
            save(false, &ids).unwrap();
            assert!(load(true).is_empty());
            save(true, &["sample".into()]).unwrap();
            save(true, &[]).unwrap();
            assert_eq!(load(false), ids);
            save(false, &[]).unwrap();
        }

        #[test]
        fn invalid_calendar_selection_fails_closed() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(FILE);
            fs::write(&path, b"[").unwrap();
            assert!(read(dir.path()).is_empty());
            fs::write(&path, br#"["", "work", "work"]"#).unwrap();
            assert_eq!(read(dir.path()), ["work"]);
            assert!(write(&path, &["new".into()]).is_err());
            assert_eq!(read(dir.path()), ["work"]);
        }
    }
}

#[cfg(all(target_os = "macos", feature = "eventkit"))]
pub(crate) use native::{load, save};

#[cfg(not(all(target_os = "macos", feature = "eventkit")))]
pub(crate) fn load(_demo: bool) -> Vec<String> {
    Vec::new()
}

#[cfg(not(all(target_os = "macos", feature = "eventkit")))]
pub(crate) fn save(_demo: bool, _selected: &[String]) -> Result<(), String> {
    Ok(())
}
