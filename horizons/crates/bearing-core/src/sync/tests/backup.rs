//! Restoring a backup on one device.
use super::*;
use crate::store::recovery;

fn restored() -> (Device, Device, i64, i64, i64) {
    let mut a = Device::new();
    let b = Device::new();
    let kept = a.add(0, "Original");
    let trashed = a.add(1, "Not deleted yet");
    sync(&a, &b);
    let backup = recovery::snapshot(&a.db, "manual").unwrap();
    a.edit(10, rename(&a.item(kept), "Renamed since"));
    a.edit(11, Edit::Delete(trashed));
    let added = a.add(12, "Added since");
    sync(&a, &b);
    recovery::restore(&a.db, &backup).unwrap();
    a.commands.clear_history();
    a.clock(START + 100);
    assert!(matches!(cursors(&a.db), Err(Error::Restored)));
    assert!(matches!(
        changes(&a.db, "", &Cursors::new()),
        Err(Error::Restored)
    ));
    (a, b, kept, trashed, added)
}

#[test]
fn a_backup_can_catch_up_with_the_other_devices() {
    let (a, b, kept, trashed, added) = restored();
    let expected = b.planner();
    rejoin(&a.db, Restore::CatchUp).unwrap();
    sync(&a, &b);
    assert_eq!(b.planner(), expected);
    assert_eq!(a.item(kept).title, "Renamed since");
    assert!(a.find(trashed).is_none() && a.find(added).is_some());
}

#[test]
fn a_backup_can_replace_the_other_devices() {
    let (mut a, mut b, kept, trashed, added) = restored();
    let expected = a.planner();
    rejoin(&a.db, Restore::UseEverywhere).unwrap();
    send(&b, &a);
    assert_eq!(a.planner(), expected);
    sync(&a, &b);
    assert_eq!(b.planner(), expected);
    assert!(b.find(added).is_none() && b.find(trashed).is_some());
    // Work continues normally in both directions.
    b.edit(200, rename(&b.item(kept), "After"));
    a.add(201, "New");
    sync(&a, &b);
    assert_eq!(b.titles(), ["After", "Not deleted yet", "New"]);
}

#[test]
fn a_backup_from_before_sync_can_join_again() {
    let dir = tempfile::tempdir().unwrap();
    let db = store::open(dir.path(), true, day()).unwrap();
    let backup = recovery::snapshot(&db, "manual").unwrap();
    enable(&db).unwrap();
    let mut a = Device {
        dir,
        db,
        commands: Commands::default(),
    };
    let b = Device::new();
    let item = a.items().remove(0);
    a.edit(1, rename(&item, "Renamed since"));
    sync(&a, &b);
    recovery::restore(&a.db, &backup).unwrap();
    assert!(matches!(cursors(&a.db), Err(Error::NotEnabled)));
    enable(&a.db).unwrap();
    sync(&a, &b);
    assert_eq!(a.item(item.id).title, "Renamed since");
}
