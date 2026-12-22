use super::github::Release;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::PathBuf};

const DAY: i64 = 24 * 60 * 60;
const FILE: &str = "updates.json";

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub automatic: bool,
    pub last_checked: Option<i64>,
    pub release: Option<Release>,
    last_attempt: Option<i64>,
    reminder: Option<(String, i64)>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            automatic: true,
            last_checked: None,
            release: None,
            last_attempt: None,
            reminder: None,
        }
    }
}

#[cfg(not(test))]
fn directory() -> io::Result<PathBuf> {
    dirs::data_local_dir()
        .map(|base| base.join("Bearing"))
        .ok_or_else(|| io::Error::other("Missing local data directory"))
}

#[cfg(test)]
fn directory() -> io::Result<PathBuf> {
    thread_local! {
        static ROOT: tempfile::TempDir = tempfile::tempdir().unwrap();
    }
    ROOT.with(|root| Ok(root.path().to_owned()))
}

fn recent(now: i64, then: i64) -> bool {
    (0..DAY).contains(&now.saturating_sub(then))
}

impl Preferences {
    pub fn load() -> Self {
        let mut prefs: Self = match directory().and_then(|dir| fs::read(dir.join(FILE))) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Self::default(),
            result => result
                .ok()
                .and_then(|data| serde_json::from_slice(&data).ok())
                // An unreadable file may contain an opt-out.
                .unwrap_or_else(|| Self {
                    automatic: false,
                    ..Self::default()
                }),
        };
        prefs.release = prefs.release.filter(Release::valid);
        prefs
    }

    pub fn save(&self) -> Result<(), String> {
        self.write()
            .map_err(|_| "Could not save update preferences.".to_owned())
    }

    fn write(&self) -> io::Result<()> {
        let dir = directory()?;
        fs::create_dir_all(&dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
        serde_json::to_writer(&mut temp, self)?;
        temp.persist(dir.join(FILE))?;
        Ok(())
    }

    pub fn due(&self, now: i64) -> bool {
        self.automatic && !self.last_attempt.is_some_and(|then| recent(now, then))
    }

    pub fn record_attempt(&mut self, now: i64) {
        self.last_attempt = Some(now);
    }

    pub fn snooze(&mut self, now: i64) {
        self.reminder = self.release.as_ref().map(|r| (r.version.clone(), now));
    }

    pub fn snoozed(&self, now: i64) -> bool {
        self.reminder.as_ref().is_some_and(|(version, then)| {
            recent(now, *then) && self.release.as_ref().is_some_and(|r| r.version == *version)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throttle_survives_failure_and_restart_and_respects_opt_out() {
        let mut prefs = Preferences::load();
        assert!(prefs.due(100));
        prefs.record_attempt(100);
        prefs.save().unwrap();
        let mut loaded = Preferences::load();
        assert_eq!(loaded.last_checked, None);
        assert!(!loaded.due(100 + DAY - 1));
        assert!(loaded.due(100 + DAY));
        assert!(loaded.due(99)); // clock moved backwards
        loaded.automatic = false;
        loaded.save().unwrap();
        assert!(!Preferences::load().due(100 + DAY));
    }

    #[test]
    fn reminder_only_hides_the_same_version_for_a_day() {
        let mut prefs = Preferences {
            release: Some(Release {
                version: "999.0.0".into(),
                notes: String::new(),
                downloads: vec![("Fake".into(), "https://example.org".into())],
            }),
            ..Preferences::default()
        };
        prefs.snooze(100);
        assert!(prefs.snoozed(100 + DAY - 1));
        assert!(!prefs.snoozed(100 + DAY));
        prefs.release.as_mut().unwrap().version = "999.0.1".into();
        assert!(!prefs.snoozed(101));
        prefs.save().unwrap();
        assert!(Preferences::load().release.is_none());
    }

    #[test]
    fn corrupt_preferences_do_not_enable_network_access() {
        fs::write(directory().unwrap().join(FILE), b"{").unwrap();
        assert!(!Preferences::load().due(100));
    }
}
