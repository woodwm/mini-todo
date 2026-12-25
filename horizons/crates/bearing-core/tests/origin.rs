//! Edits that a client made earlier, while it had no connection.
mod support;

use bearing_core::{
    domain::Change,
    mutation::*,
    service::{ApiHorizon, TaskId},
    store, sync,
};
use support::Fixture;

const NOW: i64 = 1_835_438_400_000; // The fixture's clock.
const HOUR: i64 = 3_600_000;

fn origin(at: i64, day: &str, id: Option<i64>) -> Origin {
    Origin {
        at,
        day: day.parse().unwrap(),
        id: id.map(TaskId),
    }
}

fn create(title: &str) -> Operation {
    Operation::CreateTask {
        title: title.into(),
        reference: None,
        schedule: None,
        parent: None,
        project: None,
    }
}

fn rename(f: &Fixture, id: i64, title: &str) -> Operation {
    Operation::UpdateTask {
        target: f.target(TaskId(id)),
        title: Patch::Set(title.into()),
        notes: Patch::Unchanged,
        add_tags: vec![],
        remove_tags: vec![],
    }
}

fn title(db: &mini_todo_core::Database) -> String {
    store::load(db).unwrap().remove(0).title
}

#[test]
fn a_client_chooses_the_id_of_its_task_once() {
    let (_dir, f) = Fixture::open(MutationPolicy::full());
    let made = origin(NOW, "2028-02-28", Some(1_835_000_000_000_123));
    let request = f.request("a", vec![create("Kept")]);
    let result = f.writer.apply_from(request.clone(), made).unwrap();
    assert_eq!(result.change_set.operations[0].task_id, made.id);
    assert!(f.writer.apply_from(request, made).unwrap().replayed);

    let taken = f.request("b", vec![create("Another")]);
    let twice = f.request("c", vec![create("One"), create("Two")]);
    let invalid = origin(NOW, "2028-02-28", Some(0));
    let edit = f.request("d", vec![rename(&f, made.id.unwrap().0, "Edited")]);
    for (request, made) in [
        (taken, made),
        (twice, origin(NOW, "2028-02-28", Some(7))),
        (f.request("e", vec![create("Zero")]), invalid),
        (edit, origin(NOW, "2028-02-28", Some(7))),
    ] {
        let error = f.writer.apply_from(request, made).unwrap_err();
        assert_eq!(error.code, Code::InvalidId);
    }
    assert_eq!(store::load(&f.db).unwrap().len(), 1);
}

#[test]
fn a_task_counts_as_completed_on_the_day_it_was_done() {
    let (_dir, f) = Fixture::open(MutationPolicy::full());
    for (nonce, day, counted) in [
        ("a", "2028-02-26", "2028-02-26"),
        // A phone whose clock is ahead cannot complete tasks tomorrow.
        ("b", "2028-03-04", "2028-02-29"),
    ] {
        let created = f.writer.apply(f.request(nonce, vec![create(nonce)]));
        let id = created.unwrap().change_set.operations[0].task_id.unwrap();
        let done = Operation::SetCompletion {
            target: f.target(id),
            completed: true,
        };
        let request = f.request(&format!("{nonce}-done"), vec![done]);
        f.writer
            .apply_from(request, origin(NOW, day, None))
            .unwrap();
        let items = store::load(&f.db).unwrap();
        let item = items.iter().find(|i| i.id == id.0).unwrap();
        assert_eq!(item.completed_on, Some(counted.parse().unwrap()));
    }
}

#[test]
fn an_edit_that_arrives_late_loses_to_a_later_one_elsewhere() {
    let (_dir, server) = Fixture::open(MutationPolicy::full());
    sync::enable(&server.db).unwrap();
    let made = origin(NOW, "2028-02-28", Some(7));
    let request = server.request("a", vec![create("Draft")]);
    server.writer.apply_from(request, made).unwrap();
    let desktop = tempfile::tempdir().unwrap();
    let desktop = store::open(desktop.path(), false, made.day).unwrap();
    sync::enable(&desktop).unwrap();
    let pass = |from: &mini_todo_core::Database, to: &mini_todo_core::Database| {
        let copy = sync::session(to).unwrap().copy;
        let changes = sync::changes(from, &copy, &sync::cursors(to).unwrap()).unwrap();
        sync::receive(to, &changes).unwrap();
    };
    pass(&server.db, &desktop);

    let clock = |db: &mini_todo_core::Database, at: i64| {
        db.with_connection(|c| c.execute("UPDATE sync_state SET clock=?1", [at]))
            .unwrap();
    };
    clock(&server.db, NOW + 90 * HOUR);
    let edited = |db| sync::edited(db, sync::Kind::Task, 7).unwrap()["title"];
    for (nonce, desktop_at, phone_at, wins) in [
        ("b", NOW + 2 * HOUR, NOW + HOUR, "desktop"),
        ("c", NOW + 3 * HOUR, NOW + 4 * HOUR, "phone"),
    ] {
        clock(&desktop, desktop_at);
        let item = store::load(&desktop).unwrap().remove(0);
        let details = Change::Details(7, "desktop".into(), item.notes, item.tags);
        store::commit(&desktop, details).unwrap();
        // The phone reaches the server first, long after its edit.
        let request = server.request(nonce, vec![rename(&server, 7, "phone")]);
        server
            .writer
            .apply_from(request, origin(phone_at, "2028-02-28", None))
            .unwrap();
        assert_eq!(edited(&server.db), phone_at);
        pass(&desktop, &server.db);
        pass(&server.db, &desktop);
        assert_eq!(
            (title(&server.db), title(&desktop)),
            (wins.into(), wins.into())
        );
        assert_eq!(edited(&server.db), desktop_at.max(phone_at));
    }

    // Other edits are dated by the clock again, and none is dated in the future.
    let plain = server.request("d", vec![rename(&server, 7, "now")]);
    server.writer.apply(plain).unwrap();
    assert_eq!(edited(&server.db), NOW + 90 * HOUR);
    clock(&server.db, NOW + 91 * HOUR);
    let ahead = server.request("e", vec![rename(&server, 7, "ahead")]);
    let made = origin(i64::MAX, "2028-02-28", None);
    server.writer.apply_from(ahead, made).unwrap();
    assert_eq!(edited(&server.db), NOW + 91 * HOUR);
}

#[test]
fn a_planner_without_sync_accepts_earlier_edits() {
    let (_dir, f) = Fixture::open(MutationPolicy::full());
    let mut op = create("Plain");
    if let Operation::CreateTask { schedule, .. } = &mut op {
        *schedule = Some(When {
            horizon: ApiHorizon::Week,
            date: Some("2028-02-29".parse().unwrap()),
            end_date: None,
            start: None,
            end: None,
            repeat: None,
        });
    }
    let made = origin(5, "2028-02-01", Some(9));
    f.writer.apply_from(f.request("a", vec![op]), made).unwrap();
    assert!(sync::edited(&f.db, sync::Kind::Task, 9).unwrap().is_empty());
}
