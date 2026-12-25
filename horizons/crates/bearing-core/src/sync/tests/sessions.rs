//! Copied files, replaced planners and files put back from outside Bearing.
use super::*;

/// One sync with a server, in the order the desktop does it.
fn round(device: &Device, server: &Device) -> Result<()> {
    let hello = session(&device.db)?;
    admit(&server.db, &hello)?;
    confirm(&device.db, &hello)?;
    sync(server, device);
    Ok(())
}

/// Copy a profile the way a person would, with the app closed.
fn duplicate(device: &Device) -> Device {
    let dir = tempfile::tempdir().unwrap();
    device
        .db
        .with_connection(|c| {
            c.execute(
                "VACUUM INTO ?1",
                [dir.path().join("data.db").to_str().unwrap()],
            )
        })
        .unwrap();
    let db = store::open(dir.path(), false, day()).unwrap();
    Device {
        dir,
        db,
        commands: Commands::default(),
    }
}

#[test]
fn a_copied_profile_gets_its_own_identity_and_keeps_both_notes() {
    let server = Device::new();
    let mut original = Device::new();
    let id = original.add(0, "Draft");
    round(&original, &server).unwrap();
    let mut copy = duplicate(&original);
    copy.edit(10, write_notes(&copy.item(id), "In the copy"));
    original.edit(20, write_notes(&original.item(id), "In the original"));
    round(&original, &server).unwrap();
    assert!(matches!(round(&copy, &server), Err(Error::Duplicate)));
    new_identity(&copy.db).unwrap();
    round(&copy, &server).unwrap();
    for _ in 0..2 {
        round(&original, &server).unwrap();
        round(&copy, &server).unwrap();
    }
    let notes = original.item(id).notes;
    assert!(notes.contains("In the copy") && notes.contains("In the original"));
    assert_eq!(original.planner(), copy.planner());
}

#[test]
fn a_lost_reply_costs_only_a_new_identity() {
    let server = Device::new();
    let mut device = Device::new();
    let id = device.add(0, "One");
    device.edit(5, write_notes(&device.item(id), "First"));
    round(&device, &server).unwrap();
    device.edit(10, write_notes(&device.item(id), "Second"));
    admit(&server.db, &session(&device.db).unwrap()).unwrap();
    assert!(matches!(round(&device, &server), Err(Error::Duplicate)));
    new_identity(&device.db).unwrap();
    round(&device, &server).unwrap();
    round(&device, &server).unwrap();
    // The new name still supersedes the note written under the old one.
    assert_eq!(server.item(id).notes, "Second");
    assert_eq!(server.planner(), device.planner());
}

#[test]
fn a_server_file_put_back_recovers_everything() {
    let mut server = Device::new();
    let (mut a, mut b) = (Device::new(), Device::new());
    a.add(0, "One");
    round(&a, &server).unwrap();
    round(&b, &server).unwrap();
    let old = duplicate(&server);
    b.add(10, "Two");
    round(&b, &server).unwrap();
    round(&a, &server).unwrap();
    let expected = a.planner();
    server = old;
    // Device b never comes back, so only a can return its task.
    for _ in 0..2 {
        if round(&a, &server).is_err() {
            new_identity(&a.db).unwrap();
            round(&a, &server).unwrap();
        }
    }
    assert_eq!(server.planner(), expected);
}

#[test]
fn replacing_a_planner_discards_only_its_content() {
    let mut server = Device::with(true);
    let mut device = Device::with(true);
    let old = device.add(0, "Only here");
    crate::store::recovery::set(&device.db, "theme", "Dark").unwrap();
    server.add(0, "On the server");
    let everything = changes(&server.db, "", &Cursors::new()).unwrap();
    let mut broken = everything.clone();
    broken.changes[0].versions.clear();
    let before = device.planner();
    assert!(replace(&device.db, "s", &broken).is_err());
    assert_eq!(device.planner(), before);

    replace(&device.db, "s", &everything).unwrap();
    assert_eq!(device.planner(), server.planner());
    assert!(device.find(old).is_none());
    let theme = crate::store::recovery::preference(&device.db, "theme");
    assert_eq!(theme.as_deref(), Some("Dark"));
    sync(&device, &server);
    assert!(server.find(old).is_none());
}

#[test]
fn a_device_is_not_sent_its_own_edits() {
    let server = Device::new();
    let mut a = Device::new();
    let b = Device::new();
    a.add(0, "One");
    send(&a, &server);
    assert!(a.missing(&server).is_empty());
    assert!(!b.missing(&server).is_empty());
}

#[test]
fn undo_forgets_only_what_a_sync_changed() {
    let (mut a, mut b) = (Device::new(), Device::new());
    let one = a.add(0, "One");
    let two = a.add(1, "Two");
    sync(&a, &b);
    a.commands.clear_history();
    a.edit(10, Edit::Priority(one, true));
    a.edit(11, Edit::Priority(two, true));
    a.edit(12, rename(&a.item(two), "Two here"));
    b.edit(20, write_notes(&b.item(two), "From b"));
    send(&a, &b);
    let received = send(&b, &a);
    assert_eq!(received.tasks, [two]);
    a.commands.forget(&received);
    let left: Vec<_> = a.commands.labels().map(str::to_owned).collect();
    assert_eq!(left, ["Starred · One"]);
    a.undo(30);
    assert!(!a.item(one).priority);
    assert!(a.item(two).priority);
    assert_eq!(a.item(two).notes, "From b");
    sync(&a, &b);
}
