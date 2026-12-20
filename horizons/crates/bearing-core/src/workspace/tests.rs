use super::*;
use std::error::Error;

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2028, 2, 29).unwrap()
}

#[test]
fn ownership_lasts_until_the_last_service_drops() {
    let temp = tempfile::tempdir().unwrap();
    let dir = Workspace::profile(temp.path(), false);
    assert!(Workspace::open_existing(&dir, day()).unwrap().is_none());
    assert!(!dir.exists());
    let owner = Workspace::open(&dir, false, day()).unwrap();
    assert_eq!(
        owner.directory().unwrap().canonicalize().unwrap(),
        dir.canonicalize().unwrap()
    );
    assert!(Workspace::new_id() > 0);
    let query = owner.clone().queries(
        QueryContext {
            reference_date: day(),
            timezone: "Local".into(),
        },
        AccessPolicy::default(),
    );
    let generation = owner.generation().unwrap();
    drop(owner);
    let busy = Workspace::open_existing(&dir, day()).err().unwrap();
    assert_eq!(busy.kind(), ErrorKind::Busy);
    assert_eq!(busy.code(), "profile_busy");
    assert!(busy.source().unwrap().is::<store::ProfileError>());
    assert!(matches!(
        store::open_profile(&dir, false, day()),
        Err(store::ProfileError::Busy)
    ));
    assert!(store::open(&dir, false, day()).is_err());
    query.snapshot().unwrap();
    assert_eq!(query.generation().unwrap(), generation);
    drop(query);
    let reopened = Workspace::open_existing(&dir, day()).unwrap().unwrap();
    assert_eq!(reopened.generation().unwrap(), generation);
}

#[test]
fn restore_replaces_preferences_and_tasks_only_once() {
    let temp = tempfile::tempdir().unwrap();
    let owner = Workspace::open(temp.path(), false, day()).unwrap();
    owner.set("startup", "Inbox").unwrap();
    let file = owner.snapshot("manual").unwrap();
    owner.set("startup", "Today").unwrap();
    let before = owner.generation().unwrap();
    owner.restore(&file).unwrap();
    let after = owner.generation().unwrap();
    assert_ne!(before, after);
    for _ in 0..2 {
        let snapshot = owner.reload().unwrap();
        assert_eq!(snapshot.startup, "Inbox");
        assert!(snapshot.items.is_empty());
        assert_eq!(owner.generation().unwrap(), after);
        assert_eq!(owner.snapshots().unwrap().len(), 2);
    }
    assert_eq!(
        owner
            .commit(Change::Complete(-1, true))
            .err()
            .unwrap()
            .kind(),
        ErrorKind::Conflict
    );
}

#[test]
fn known_and_unknown_outcomes_are_distinct() {
    assert_ne!(ErrorKind::Recovery, ErrorKind::OutcomeUnknown);
    assert_eq!(ErrorKind::Recovery.code(), "profile_busy");
    assert_eq!(ErrorKind::OutcomeUnknown.code(), "outcome_unknown");
    assert_eq!(
        ErrorKind::from(crate::mutation::Code::PreviewStale),
        ErrorKind::Conflict
    );
    assert_eq!(
        ErrorKind::from(crate::service::ServiceError::PermissionDenied),
        ErrorKind::Denied
    );
}

#[test]
fn profile_root_moves_once_only_when_all_profiles_are_idle() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path();
    let old = base.join("Horizons");
    let new = base.join("Bearing");
    Workspace::migrate_profiles(base).unwrap();
    assert!(!new.exists());
    let mut generations = vec![];
    for name in ["Personal", "Demo", "BoardDemo"] {
        let dir = old.join(name);
        let db = Workspace::open(&dir, false, day()).unwrap();
        generations.push((name, db.generation().unwrap()));
        std::fs::create_dir_all(dir.join("Snapshots")).unwrap();
        std::fs::write(dir.join("Snapshots/keep"), b"original").unwrap();
        assert_eq!(
            Workspace::migrate_profiles(base).unwrap_err().kind(),
            ErrorKind::Busy
        );
        assert!(!new.exists());
    }
    Workspace::migrate_profiles(base).unwrap();
    Workspace::migrate_profiles(base).unwrap();
    assert!(!old.exists());
    for (name, generation) in generations {
        let dir = new.join(name);
        assert_eq!(
            std::fs::read(dir.join("Snapshots/keep")).unwrap(),
            b"original"
        );
        assert_eq!(
            Workspace::open_existing(&dir, day())
                .unwrap()
                .unwrap()
                .generation()
                .unwrap(),
            generation
        );
    }
}

#[test]
fn conflicting_profile_roots_are_never_merged() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path();
    for name in ["Bearing", "Horizons"] {
        let dir = base.join(name).join("Personal");
        Workspace::open(&dir, false, day()).unwrap();
        std::fs::write(dir.join("marker"), name).unwrap();
    }
    assert_eq!(
        Workspace::migrate_profiles(base).unwrap_err().kind(),
        ErrorKind::Storage
    );
    for name in ["Bearing", "Horizons"] {
        assert_eq!(
            std::fs::read_to_string(base.join(name).join("Personal/marker")).unwrap(),
            name
        );
    }
}
