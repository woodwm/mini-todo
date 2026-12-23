//! The optional record of recent errors, kept beside the profile's database.
//!
//! The file is the opt-in: recording is on only while it exists. Recording never creates it,
//! so turning recording off deletes the history and nothing can bring it back.
use super::{Event, KINDS, Operation, Problem, SourcePath};
use bearing_core::ErrorKind;
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError, TryLockError},
    time::Duration,
};

pub(crate) const FILE: &str = "problem-log.txt";
const KEPT: usize = 50;
// Far more than `KEPT` lines. Anything longer was not written by Bearing.
const LIMIT: u64 = 16 * 1024;

static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

// At most about a tenth of a second.
fn try_lock_briefly() -> Option<MutexGuard<'static, ()>> {
    for _ in 0..50 {
        match LOCK.try_lock() {
            Ok(guard) => return Some(guard),
            Err(TryLockError::Poisoned(guard)) => return Some(guard.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    None
}

#[derive(Clone)]
pub(crate) struct Log(PathBuf);

impl Log {
    pub fn in_dir(dir: &Path) -> Self {
        Self(dir.join(FILE))
    }

    pub fn enabled(&self) -> bool {
        self.0.is_file()
    }

    pub fn set_enabled(&self, enabled: bool) -> io::Result<()> {
        let _guard = lock();
        if enabled {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.0)
                .map(drop)
        } else {
            match fs::remove_file(&self.0) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        }
    }

    pub fn failure(&self, operation: Operation, kind: Option<ErrorKind>) {
        let _guard = lock();
        // Recording is best effort. A failure here must not replace the one being reported.
        let _ = self.append(Problem::Failure(operation, kind));
    }

    /// Records panics, then lets the previous hook run as before.
    pub fn record_panics(&self) {
        let log = self.clone();
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            previous(info);
            // Nothing here may panic or block. The panic may have happened while this
            // thread held the lock, so try for a moment and then give up.
            let Some(_guard) = try_lock_briefly() else {
                return;
            };
            let location = info
                .location()
                .and_then(|at| Some((SourcePath::trim(at.file())?, at.line(), at.column())));
            let _ = log.append(Problem::Panic(location));
        }));
    }

    pub fn events(&self) -> Vec<Event> {
        let _guard = lock();
        let mut text = String::new();
        let read = fs::File::open(&self.0).and_then(|f| f.take(LIMIT).read_to_string(&mut text));
        if read.is_err() {
            return Vec::new();
        }
        parse(&text)
    }

    // The caller holds the lock.
    fn append(&self, problem: Problem) -> io::Result<()> {
        // No `create`: a missing file means the user has not opted in.
        let mut file = OpenOptions::new().read(true).write(true).open(&self.0)?;
        let mut text = String::new();
        // Start again if the file is unreadable.
        if (&file).take(LIMIT).read_to_string(&mut text).is_err() {
            text.clear();
        }
        let mut events = parse(&text);
        let at = chrono::Utc::now().timestamp();
        events.push(Event { at, problem });
        let skip = events.len().saturating_sub(KEPT);
        let text: String = events.iter().skip(skip).map(line).collect();
        file.set_len(0)?;
        file.rewind()?;
        file.write_all(text.as_bytes())
    }
}

fn line(event: &Event) -> String {
    let at = event.at;
    match &event.problem {
        Problem::Failure(operation, kind) => {
            let kind = kind.map_or("-", ErrorKind::code);
            format!("{at} {} {kind}\n", operation.code())
        }
        Problem::Panic(Some((path, line, column))) => {
            format!("{at} panic {} {line} {column}\n", path.as_str())
        }
        Problem::Panic(None) => format!("{at} panic\n"),
    }
}

// Only lines that match a known shape come back, so an edited file cannot add free text.
fn parse(text: &str) -> Vec<Event> {
    text.lines()
        .filter_map(|line| {
            let mut words = line.split(' ');
            let at = words.next()?.parse().ok()?;
            let code = words.next()?;
            let problem = if code == "panic" {
                match words.next() {
                    None => Problem::Panic(None),
                    Some(path) => {
                        let path = SourcePath::trim(path)?;
                        let line = words.next()?.parse().ok()?;
                        let column = words.next()?.parse().ok()?;
                        Problem::Panic(Some((path, line, column)))
                    }
                }
            } else {
                let operation = Operation::ALL.into_iter().find(|o| o.code() == code)?;
                let kind = match words.next()? {
                    "-" => None,
                    word => Some(KINDS.into_iter().find(|k| k.code() == word)?),
                };
                Problem::Failure(operation, kind)
            };
            words.next().is_none().then_some(Event { at, problem })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problems(log: &Log) -> Vec<Problem> {
        log.events().into_iter().map(|e| e.problem).collect()
    }

    #[test]
    fn recording_is_off_until_asked_and_turning_it_off_deletes() {
        let dir = tempfile::tempdir().unwrap();
        let log = Log::in_dir(dir.path());
        assert!(!log.enabled());
        log.failure(Operation::Save, None);
        assert!(!log.enabled() && log.events().is_empty());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);

        log.set_enabled(true).unwrap();
        log.failure(Operation::Export, Some(ErrorKind::Storage));
        assert_eq!(
            problems(&log),
            [Problem::Failure(
                Operation::Export,
                Some(ErrorKind::Storage)
            )]
        );
        // Turning it on again keeps what is there.
        log.set_enabled(true).unwrap();
        assert_eq!(log.events().len(), 1);

        log.set_enabled(false).unwrap();
        log.set_enabled(false).unwrap();
        log.failure(Operation::Save, None);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn keeps_only_the_latest_events() {
        let dir = tempfile::tempdir().unwrap();
        let log = Log::in_dir(dir.path());
        log.set_enabled(true).unwrap();
        for _ in 0..KEPT {
            log.failure(Operation::Save, Some(ErrorKind::Conflict));
        }
        log.failure(Operation::Backup, None);
        let events = problems(&log);
        assert_eq!(events.len(), KEPT);
        assert_eq!(events[KEPT - 1], Problem::Failure(Operation::Backup, None));
        assert!(fs::metadata(dir.path().join(FILE)).unwrap().len() < LIMIT);
    }

    #[test]
    fn every_code_survives_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let log = Log::in_dir(dir.path());
        log.set_enabled(true).unwrap();
        let mut written = Vec::new();
        for operation in Operation::ALL {
            log.failure(operation, None);
            written.push(Problem::Failure(operation, None));
        }
        for kind in KINDS {
            log.failure(Operation::Save, Some(kind));
            written.push(Problem::Failure(Operation::Save, Some(kind)));
        }
        assert_eq!(problems(&log), written);
    }

    #[test]
    fn text_added_to_the_file_is_not_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let log = Log::in_dir(dir.path());
        fs::write(
            dir.path().join(FILE),
            "My secret task\n1 save_failed secret\n2 secret -\n3 save_failed - secret\n\
             4 panic my secret 1 2\n5 save_failed -\n",
        )
        .unwrap();
        assert_eq!(problems(&log), [Problem::Failure(Operation::Save, None)]);
        fs::write(dir.path().join(FILE), [0xff, 0xfe]).unwrap();
        assert!(log.events().is_empty());
        log.failure(Operation::Save, None);
        assert_eq!(log.events().len(), 1);
    }

    #[test]
    fn a_panic_keeps_its_location_and_not_its_message() {
        let dir = tempfile::tempdir().unwrap();
        let log = Log::in_dir(dir.path());
        log.set_enabled(true).unwrap();
        log.record_panics();
        let title = "SENTINEL-panic-message";
        std::panic::catch_unwind(|| panic!("could not draw {title}")).unwrap_err();
        let text = fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(text.contains(" panic src/report/log.rs "), "{text}");
        assert!(!text.contains("SENTINEL"), "{text}");

        // A panic while the lock is held is dropped, without a deadlock.
        std::panic::catch_unwind(|| {
            let _guard = lock();
            panic!("inside the log");
        })
        .unwrap_err();

        log.set_enabled(false).unwrap();
        std::panic::catch_unwind(|| panic!("after opting out")).unwrap_err();
        assert!(!log.enabled());
    }
}
