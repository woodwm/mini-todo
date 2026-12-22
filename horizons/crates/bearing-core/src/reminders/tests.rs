use super::*;
use crate::domain::{Change, Horizon, Placement, Repeat, Schedule};

fn active() -> Reminders {
    Reminders {
        enabled: true,
        ..Reminders::default()
    }
}

fn task() -> Item {
    Item {
        id: 1,
        title: "Review".into(),
        notes: String::new(),
        tags: String::new(),
        priority: false,
        done: false,
        completed_on: None,
        lane: Horizon::Today,
        period: Some("2038-06-18".parse().unwrap()),
        schedule: Schedule {
            block: Some((540, 600)),
            ..Schedule::default()
        },
        project: None,
        column: None,
        parent: None,
        progress: (0, 0),
        deadline: None,
    }
}

#[test]
fn multiple_leads_dedup_and_stale_actions() {
    let mut rules = active();
    let mut items = [task()];
    let day = items[0].period.unwrap();
    let start = local_time(day, 540).unwrap();
    items[0].deadline = Some(day);
    rules.set_leads(1, Some(vec![10, 0, 10]));
    let alerts = rules.plan(&items, start - 900);
    assert_eq!(
        alerts.iter().map(|a| a.at).collect::<Vec<_>>(),
        vec![start - 600, start]
    );
    let key = &alerts[0].key;
    assert!(!key.contains(':'));
    rules.mark(&items, &alerts[0]);
    assert_eq!(rules.matches(&items, key), Some(1));
    assert_eq!(rules.plan(&items, start).len(), 1);
    rules.snooze(key, start + 120);
    assert_eq!(rules.plan(&items, start)[1].at, start + 120);
    items[0].period = day.succ_opt();
    assert!(rules.matches(&items, key).is_none());
    items[0].done = true;
    assert!(rules.plan(&items, start).is_empty());
}

#[test]
fn custom_on_inbox_and_missed_window() {
    let mut item = task();
    item.lane = Horizon::Inbox;
    item.period = None;
    item.schedule = Schedule::default();
    let items = [item];
    let mut rules = Reminders::default();
    rules.set_custom(1, Some(100));
    rules.set_leads(1, Some(vec![]));
    assert!(rules.plan(&items, 100).is_empty());
    rules.enabled = true;
    assert_eq!(rules.plan(&items, 101).len(), 1);
    assert_eq!(rules.plan(&items, 200).len(), 1);
    assert!(rules.plan(&items, 100 + RECOVERY + 1).is_empty());
    rules.recover = false;
    assert!(rules.plan(&items, 200).is_empty());
    rules.set_custom(1, None);
    assert!(rules.plan(&items, 100).is_empty());
}

#[test]
fn deadline_without_time_respects_leads_and_opt_out() {
    let mut rules = active();
    let mut items = [task()];
    let day = items[0].period.unwrap();
    items[0].schedule = Schedule::default();
    items[0].deadline = Some(day);
    let due = local_time(day, 540).unwrap();
    assert_eq!(rules.plan(&items, 0)[0].at, due);
    rules.set_leads(1, Some(vec![60]));
    assert_eq!(rules.plan(&items, 0)[0].at, due - 3600);
    rules.set_leads(1, Some(vec![]));
    assert!(rules.plan(&items, 0).is_empty());
    rules.set_leads(1, None);
    rules.deadline_hour = None;
    assert!(rules.plan(&items, 0).is_empty());
}

#[test]
fn completion_inherits_relative_leads_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let item = task();
    let day = item.period.unwrap();
    let db = Workspace::open(dir.path(), false, day).unwrap();
    let first = db
        .commit(Change::Create {
            title: item.title,
            place: Placement::new(Horizon::Today, day),
            parent: None,
            project: None,
            schedule: Schedule {
                repeat: Repeat::Daily,
                ..item.schedule
            },
        })
        .unwrap()
        .created
        .unwrap();
    let mut rules = active();
    rules.set_leads(first, Some(vec![30]));
    rules.set_custom(first, Some(100));
    rules.save(&db).unwrap();
    let next = db
        .commit(Change::Complete(first, true))
        .unwrap()
        .created
        .unwrap();
    drop(db);
    let db = Workspace::open(dir.path(), false, day).unwrap();
    let mut restored = Reminders::load(&db);
    assert_eq!(restored.leads(next), Some(&[30][..]));
    assert_eq!(restored.custom(next), None);
    let items = db.load().unwrap();
    let alerts = restored.plan(&items, 0);
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].id, next);
    restored.set_leads(next, None);
    restored.mark(&items, &alerts[0]);
    restored.save(&db).unwrap();
    let reloaded = Reminders::load(&db);
    assert_eq!(reloaded.leads(next), None);
    assert_eq!(reloaded.plan(&items, 0)[0].at, alerts[0].at + 20 * 60);
}

#[test]
fn snoozing_until_the_next_lead_delivers_only_once() {
    let items = [task()];
    let mut rules = active();
    rules.set_leads(1, Some(vec![10, 0]));
    let scheduled = rules.plan(&items, 0);
    let start = scheduled[1].at;
    rules.snooze(&scheduled[0].key, start);
    let due = rules.plan(&items, start);
    assert_eq!(due.len(), 1);
    rules.mark(&items, &due[0]);
    assert!(rules.plan(&items, start + 1).is_empty());
}
