//! Delivery: repeats, gaps, bad input and what a sync touches.
use super::*;
use crate::{
    mutation::{Actor, ActorKind, ExecutionContext, LocalClock, MutationPolicy, MutationRequest},
    service::QueryContext,
};

#[test]
fn a_quiet_sync_sends_nothing_and_leaves_revisions_alone() {
    let mut a = Device::with(true);
    let b = Device::new();
    sync(&a, &b);
    sync(&a, &b);
    let revisions = |d: &Device| -> Vec<(i64, i64)> {
        d.db.with_connection(|c| {
            c.prepare("SELECT task_id,revision FROM task_revisions ORDER BY task_id")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect()
        })
        .unwrap()
    };
    let before = revisions(&b);
    assert_eq!(send(&a, &b), Received::default());
    assert!(b.missing(&a).is_empty());
    assert_eq!(revisions(&b), before);

    let item = a.items().into_iter().find(|i| i.parent.is_none()).unwrap();
    a.edit(1, rename(&item, "Renamed"));
    let received = send(&a, &b);
    assert_eq!(received.tasks, [item.id]);
    assert!(!received.reordered);
    let after = revisions(&b);
    let touched: Vec<_> = before.iter().zip(&after).filter(|(x, y)| x != y).collect();
    assert_eq!(touched.len(), 1);
}

#[test]
fn messages_can_repeat_but_not_skip() {
    let mut a = Device::new();
    let b = Device::new();
    a.add(0, "One");
    let first = changes(&a.db, "", &Cursors::new()).unwrap();
    receive(&b.db, &first).unwrap();
    assert_eq!(receive(&b.db, &first).unwrap(), Received::default());
    let position = cursors(&b.db).unwrap();
    a.add(1, "Two");
    let second = changes(&a.db, "", &position).unwrap();
    let c = Device::new();
    assert!(matches!(receive(&c.db, &second), Err(Error::Gap)));
    receive(&b.db, &second).unwrap();
    // An old message arriving late changes nothing.
    receive(&b.db, &first).unwrap();
    assert_eq!(a.planner(), b.planner());
}

#[test]
fn an_unreadable_message_changes_nothing() {
    let mut a = Device::new();
    let mut b = Device::new();
    let id = a.add(0, "One");
    sync(&a, &b);
    b.add(1, "Local");
    let before = b.planner();
    a.edit(2, rename(&a.item(id), "Changed"));
    let good = b.missing(&a);
    for (field, value) in [
        ("when", serde_json::json!({"lane": 9})),
        (
            "when",
            serde_json::json!({"lane":9,"period":null,"cadence":0,"anchor":null,"starts":null,"ends":null,"extra_days":0}),
        ),
        ("title", serde_json::json!(5)),
        ("removed", serde_json::json!("yes")),
    ] {
        let mut bad = good.clone();
        let mut change = bad.changes[0].clone();
        change.field = field.into();
        change.versions[0].at += 1_000_000;
        change.versions[0].value = value;
        bad.changes.push(change);
        assert!(receive(&b.db, &bad).is_err(), "{field}");
        assert_eq!(b.planner(), before);
    }
    let mut newer = good.clone();
    newer.protocol += 1;
    assert!(matches!(receive(&b.db, &newer), Err(Error::Protocol(2))));
    receive(&b.db, &good).unwrap();
    assert_eq!(b.item(id).title, "Changed");
    sync(&a, &b);
}

#[test]
fn a_profile_without_sync_is_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let db = store::open(dir.path(), true, day()).unwrap();
    assert!(matches!(cursors(&db), Err(Error::NotEnabled)));
    let extra: i64 = db
        .with_connection(|c| {
            c.query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name GLOB 'hz_sync_*'
                 OR name IN ('sync_state','sync_dirty','sync_fields','sync_peers')",
                [],
                |r| r.get(0),
            )
        })
        .unwrap();
    assert_eq!(extra, 0);
}

#[test]
fn command_line_edits_sync_too() {
    let a = Device::new();
    let b = Device::new();
    let workspace_context = ExecutionContext {
        workspace_id: "test".into(),
        actor: Actor {
            id: "cli".into(),
            kind: ActorKind::Cli,
        },
        policy: MutationPolicy::full(),
        timezone: "Local".into(),
    };
    let dir = a.dir.path().to_owned();
    drop(a.db);
    let workspace = crate::Workspace::open(&dir, false, day()).unwrap();
    let generation = workspace.generation().unwrap();
    let query = QueryContext {
        reference_date: day(),
        timezone: "Local".into(),
    };
    assert!(workspace.queries(query, Default::default()).today().is_ok());
    let request = MutationRequest::from_json(
        &serde_json::to_vec(&serde_json::json!({
            "api_version": 1, "generation": generation,
            "request_id": format!("{}-sync1", chrono::Local::now().timestamp()),
            "operations": [
                {"op":"create_task","ref":"a","title":"Parent"},
                {"op":"create_task","title":"Child","parent":{"temp_ref":"a"}}
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    let writes = workspace.mutations(workspace_context, std::sync::Arc::new(LocalClock));
    writes.preview(request.clone()).unwrap();
    writes.apply(request).unwrap();
    drop((writes, workspace));
    let db = store::open(&dir, false, day()).unwrap();
    let message = changes(&db, "", &Cursors::new()).unwrap();
    receive(&b.db, &message).unwrap();
    let items = b.items();
    assert_eq!(b.titles(), ["Parent", "Child"]);
    assert_eq!(items[1].parent, Some(items[0].id));
}

// cargo test --release --locked -p bearing-core --lib measure_sync -- --ignored --nocapture
#[test]
#[ignore = "local sync benchmark with 1 KiB of notes per task"]
fn measure_sync() {
    for count in [1_000, 10_000] {
        let time = |label: &str, run: &mut dyn FnMut()| {
            let start = std::time::Instant::now();
            run();
            eprintln!("{count} tasks, {label}: {:?}", start.elapsed());
        };
        let dir = tempfile::tempdir().unwrap();
        let db = store::open(dir.path(), false, day()).unwrap();
        db.with_transaction(|tx| -> rusqlite::Result<()> {
            let mut insert =
                tx.prepare("INSERT INTO todos(id,title,sort_order) VALUES(?1,'Test task',?1)")?;
            let mut place =
                tx.prepare("INSERT INTO placements(item,lane,notes) VALUES(?1,5,?2)")?;
            for id in 1..=count {
                insert.execute([id])?;
                place.execute((id, "x".repeat(1024)))?;
            }
            Ok(())
        })
        .unwrap();
        let size = |db: &Database| -> i64 {
            db.with_connection(|c| {
                let pages = |name| c.query_row(name, [], |r| r.get::<_, i64>(0));
                Ok(pages("PRAGMA page_count")? * pages("PRAGMA page_size")? / 1024)
            })
            .unwrap()
        };
        let before = size(&db);
        time("enable", &mut || enable(&db).unwrap());
        let mut a = Device {
            dir,
            db,
            commands: Commands::default(),
        };
        let b = Device::new();
        time("first sync", &mut || sync(&a, &b));
        let item = a.items().remove(count as usize / 2);
        a.edit(1, rename(&item, "Renamed"));
        let mut message = None;
        time("collect one edit", &mut || {
            message = Some(b.missing(&a));
        });
        let message = message.unwrap();
        time("receive one edit", &mut || {
            receive(&b.db, &message).unwrap();
        });
        eprintln!(
            "{count} tasks, one edit is {} bytes, database {before} -> {} KiB",
            serde_json::to_string(&message).unwrap().len(),
            size(&a.db)
        );
    }
}
