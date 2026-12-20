//! Run this integration test binary as a second process. Ready and release
//! markers are outside the profile, so neither process needs to inspect a lock.
use chrono::NaiveDate;
use horizons_core::{
    service::{AccessPolicy, HorizonsService, QueryContext},
    store::{self, ProfileError},
};
use std::{
    env, fs,
    path::Path,
    process::{Child, Command},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const CHILD_ROOT: &str = "HORIZONS_TEST_LOCK_CHILD_ROOT";
const LIMIT: Duration = Duration::from_secs(30);

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2028, 2, 29).unwrap()
}

#[test]
#[ignore = "helper started by the profile lock tests"]
fn child_holds_profile() {
    let Some(root) = env::var_os(CHILD_ROOT) else {
        return;
    };
    let root = Path::new(&root);
    let _db = store::open_profile(&root.join("Personal"), false, day()).unwrap();
    fs::write(root.join("ready"), []).unwrap();
    let deadline = Instant::now() + LIMIT;
    while !root.join("release").exists() {
        assert!(
            Instant::now() < deadline,
            "parent did not release the child"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

// Reap even when an assertion fails. The child also has its own deadline in
// case the parent test process is terminated.
struct Owner(Child);

impl Drop for Owner {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Owner {
    fn start(root: &Path) -> Self {
        let mut owner = Self(
            Command::new(env::current_exe().unwrap())
                .args(["--ignored", "--exact", "child_holds_profile"])
                .env(CHILD_ROOT, root)
                .spawn()
                .unwrap(),
        );
        let deadline = Instant::now() + LIMIT;
        while !root.join("ready").exists() {
            assert_eq!(
                owner.0.try_wait().unwrap(),
                None,
                "child exited before acquiring profile"
            );
            assert!(Instant::now() < deadline, "child did not acquire profile");
            thread::sleep(Duration::from_millis(10));
        }
        owner
    }

    fn finish(mut self, root: &Path, kill: bool) {
        if kill {
            self.0.kill().unwrap();
        } else {
            fs::write(root.join("release"), []).unwrap();
        }
        let deadline = Instant::now() + LIMIT;
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                assert_eq!(status.success(), !kill);
                break;
            }
            assert!(Instant::now() < deadline, "child did not exit");
            thread::sleep(Duration::from_millis(10));
        }
    }
}

fn assert_busy(profile: &Path) {
    let Err(error) = store::open_profile(profile, false, day()) else {
        panic!("second owner opened the profile");
    };
    assert!(matches!(error, ProfileError::Busy));
    assert_eq!(error.code(), "profile_busy");
    assert!(store::open(profile, false, day()).is_err());
}

#[test]
fn owning_process_excludes_only_its_profile_until_normal_exit() {
    let root = tempfile::tempdir().unwrap();
    let personal = root.path().join("Personal");
    let owner = Owner::start(root.path());
    assert_busy(&personal);
    let _demo = store::open_profile(&root.path().join("Demo"), true, day()).unwrap();
    assert_busy(&personal);
    owner.finish(root.path(), false);
    store::open(&personal, false, day()).unwrap();
}

#[test]
fn abrupt_exit_releases_ownership_without_removing_the_lock_file() {
    let root = tempfile::tempdir().unwrap();
    let personal = root.path().join("Personal");
    let owner = Owner::start(root.path());
    assert_busy(&personal);
    owner.finish(root.path(), true);
    assert!(personal.join(".horizons.lock").is_file());
    let db = store::open_profile(&personal, false, day()).unwrap();
    assert!(store::load(&db).unwrap().is_empty());
}

#[test]
fn service_keeps_ownership_until_the_last_database_handle_drops() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(store::open(root.path(), false, day()).unwrap());
    let service = HorizonsService::new(
        db.clone(),
        QueryContext {
            reference_date: day(),
            timezone: "UTC".into(),
        },
        AccessPolicy::default(),
    );
    drop(db);
    assert_busy(root.path());
    service.snapshot().unwrap();
    drop(service);
    store::open_profile(root.path(), false, day()).unwrap();
}
