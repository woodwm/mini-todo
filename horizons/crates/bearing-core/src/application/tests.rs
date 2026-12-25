use super::*;
use crate::domain::{Email, Horizon, Placement, Repeat, Schedule, Step, workflow};
use crate::execution::OperationOutcome;
use chrono::NaiveDateTime;

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 1, 5).unwrap()
}

fn at(hour: u32, minute: u32) -> NaiveDateTime {
    day().and_hms_opt(hour, minute, 0).unwrap()
}

fn times(commands: &Commands) -> Vec<NaiveDateTime> {
    commands.timed_labels().map(|(_, at)| at).collect()
}

fn create(title: &str) -> Change {
    Change::Create {
        title: title.into(),
        place: Placement::new(Horizon::Today, day()),
        parent: None,
        schedule: Schedule {
            repeat: Repeat::Weekly,
            ..Default::default()
        },
        project: None,
    }
}

#[test]
fn failed_writes_and_failed_undo_preserve_the_last_command() {
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
    let mut commands = Commands::default();
    let mut items = vec![];
    let mut projects = vec![];
    let saved = PreparedCommand::new(create("A"), &items, &projects, day())
        .execute(&db)
        .unwrap();
    commands.apply(saved, &mut items, &mut projects);
    let id = items[0].id;
    let change = Change::Priority(id, true);
    let saved = PreparedCommand::new(change, &items, &projects, day())
        .execute(&db)
        .unwrap();
    commands.apply(saved, &mut items, &mut projects);
    let invalid = Change::Assign(id, Some((-1, None)));
    assert!(
        PreparedCommand::new(invalid, &items, &projects, day())
            .execute(&db)
            .is_err()
    );
    db.with_connection(|c| {
        c.execute_batch(
            "CREATE TRIGGER block_undo BEFORE DELETE ON priorities
                         BEGIN SELECT RAISE(ABORT, 'blocked'); END;",
        )
    })
    .unwrap();
    assert!(commands.undo().unwrap().execute(&db).is_err());
    assert!(items[0].priority && store::load(&db).unwrap()[0].priority);
    db.with_connection(|c| c.execute_batch("DROP TRIGGER block_undo"))
        .unwrap();
    let saved = commands.undo().unwrap().execute(&db).unwrap();
    commands.apply(saved, &mut items, &mut projects);
    assert!(!items[0].priority);
}

#[test]
fn batch_undo_removes_only_generated_occurrences() {
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
    let mut commands = Commands::default();
    let mut items = vec![];
    let mut projects = vec![];
    for change in [create("A"), create("B")] {
        let saved = PreparedCommand::new(change, &items, &projects, day())
            .execute(&db)
            .unwrap();
        commands.apply(saved, &mut items, &mut projects);
    }
    let batch = Change::Batch(items.iter().map(|i| Change::Complete(i.id, true)).collect());
    let saved = PreparedCommand::new(batch, &items, &projects, day())
        .execute(&db)
        .unwrap();
    commands.apply(saved, &mut items, &mut projects);
    assert_eq!(items.len(), 4);
    let saved = commands.undo().unwrap().execute(&db).unwrap();
    commands.apply(saved, &mut items, &mut projects);
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|i| !i.done));
    for _ in 0..2 {
        let command = commands.undo().unwrap();
        commands.apply(command.execute(&db).unwrap(), &mut items, &mut projects);
    }
    assert!(!commands.can_undo());
    assert!(items.is_empty() && store::load(&db).unwrap().is_empty());
}

#[test]
fn document_saves_share_the_original_inverse_until_another_command() {
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
    let mut items = store::commit(&db, create("Original")).unwrap().items;
    let mut commands = Commands::default();
    let item = &mut items[0];
    let slot = commands.record_document(item, None, at(9, 0));
    item.title = "Draft".into();
    assert_eq!(commands.record_document(item, Some(slot), at(9, 5)), slot);
    assert_eq!(times(&commands), [at(9, 5)]);
    assert!(
        matches!(commands.undo().unwrap().change(), Change::Details(_, title, ..) if title == "Original")
    );
    let change = Change::Priority(item.id, true);
    let saved = PreparedCommand::new(change, &items, &[], day())
        .execute(&db)
        .unwrap();
    commands.apply(saved, &mut items, &mut vec![]);
    assert_eq!(
        commands.record_document(&items[0], Some(slot), at(9, 10)),
        slot + 2
    );
    commands.clear_history();
    assert!(commands.undo().is_none());
}

#[test]
fn period_notes_share_boundary_weeks_and_undo_independently_of_tasks() {
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
    let mut commands = Commands::default();
    let (mut items, mut projects) = (vec![], vec![]);
    let monday = Placement::new(Horizon::Week, "2026-02-23".parse().unwrap());
    let sunday = Placement::new(Horizon::Week, "2026-03-01".parse().unwrap());
    let month = Placement::new(Horizon::Month, sunday.date);
    assert!(store::load_period_notes(&db).unwrap().is_empty());
    for (place, old, new) in [
        (monday, "", "Week 1"),
        (sunday, "Week 1", "Teaching Week 1"),
        (month, "", "Teaching"),
        (monday, "Teaching Week 1", " "),
    ] {
        let change = Change::PeriodNote(place, old.into(), new.into());
        let saved = PreparedCommand::new(change, &items, &projects, day())
            .execute(&db)
            .unwrap();
        commands.apply(saved, &mut items, &mut projects);
    }
    assert_eq!(store::load_period_notes(&db).unwrap().len(), 1);
    for expected in ["Teaching Week 1", "Teaching Week 1", "Week 1"] {
        let saved = commands.undo().unwrap().execute(&db).unwrap();
        commands.apply(saved, &mut items, &mut projects);
        assert_eq!(store::load_period_notes(&db).unwrap()[&monday], expected);
    }
    assert!(store::load(&db).unwrap().is_empty());
    drop(db);
    let db = store::open(root.path(), false, day()).unwrap();
    assert_eq!(store::load_period_notes(&db).unwrap()[&monday], "Week 1");
}

#[test]
fn history_range_is_atomic_and_flattens_bulk_actions() {
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
    let mut commands = Commands::default();
    let mut items = vec![];
    let mut projects = vec![];
    for change in [create("A"), create("B")] {
        let saved = PreparedCommand::new(change, &items, &projects, day())
            .execute(&db)
            .unwrap();
        commands.apply(saved, &mut items, &mut projects);
    }
    let id = items[0].id;
    for change in [
        Change::Priority(id, true),
        Change::Batch(items.iter().map(|i| Change::Complete(i.id, true)).collect()),
    ] {
        let saved = PreparedCommand::new(change, &items, &projects, day())
            .execute(&db)
            .unwrap();
        commands.apply(saved, &mut items, &mut projects);
    }
    assert_eq!(
        commands.labels().collect::<Vec<_>>(),
        [
            "Completed · 2 tasks",
            "Starred · A",
            "Created · B",
            "Created · A"
        ]
    );
    assert!(commands.undo_count(0).is_none() && commands.undo_count(5).is_none());
    db.with_connection(|c| c.execute_batch("CREATE TRIGGER block_range BEFORE DELETE ON priorities BEGIN SELECT RAISE(ABORT,'blocked'); END;")).unwrap();
    assert!(commands.undo_count(2).unwrap().execute(&db).is_err());
    let persisted = store::load(&db).unwrap();
    assert_eq!(persisted.len(), 4);
    assert!(persisted[0].priority && persisted[0].done && persisted[1].done);
    assert_eq!(commands.labels().len(), 4);
    db.with_connection(|c| c.execute_batch("DROP TRIGGER block_range"))
        .unwrap();
    commands.apply(
        commands.undo_count(2).unwrap().execute(&db).unwrap(),
        &mut items,
        &mut projects,
    );
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|i| !i.done && !i.priority));
    assert_eq!(commands.labels().len(), 2);
}

#[test]
fn undo_child_then_parent_deletion_restores_all_links() {
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
    let mut commands = Commands::default();
    let mut items = store::commit(&db, create("Parent")).unwrap().items;
    let mut projects = vec![];
    let parent = items[0].id;
    for title in ["First", "Second"] {
        let mut child = create(title);
        if let Change::Create { parent: link, .. } = &mut child {
            *link = Some(parent);
        }
        items = store::commit(&db, child).unwrap().items;
    }
    for count in [1, 2] {
        for id in [items[1].id, parent] {
            let saved = PreparedCommand::new(Change::Delete(id), &items, &projects, day())
                .execute(&db)
                .unwrap();
            commands.apply(saved, &mut items, &mut projects);
        }
        while commands.can_undo() {
            let saved = commands.undo_count(count).unwrap().execute(&db).unwrap();
            commands.apply(saved, &mut items, &mut projects);
        }
        assert_eq!(items[0].progress, (0, 2));
        assert!(items[1..].iter().all(|item| item.parent == Some(parent)));
    }
}

#[test]
fn mixed_batch_records_evolving_values_and_generated_ids_once() {
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
    let mut commands = Commands::default();
    let mut items = store::commit(&db, create("Original")).unwrap().items;
    let mut projects = vec![];
    let id = items[0].id;
    let batch = Change::Batch(vec![
        create("First"),
        Change::Priority(id, false),
        Change::Details(id, "Middle".into(), "private".into(), "abc".into()),
        Change::Details(id, "Final".into(), "updated".into(), "def".into()),
        Change::Complete(id, true),
        Change::Complete(id, true),
        Change::Complete(id, false),
        Change::Complete(id, true),
        create("Last"),
    ]);
    let saved = PreparedCommand::new(batch, &items, &projects, day())
        .execute(&db)
        .unwrap();
    let outcomes = saved.outcomes();
    assert_eq!(outcomes.len(), 9);
    assert!(!outcomes[1].changed && !outcomes[5].changed);
    let (first, next, last) = (
        outcomes[0].created.unwrap(),
        outcomes[4].occurrence.unwrap(),
        outcomes[8].created.unwrap(),
    );
    assert!(outcomes[7].occurrence.is_none());
    commands.apply(saved, &mut items, &mut projects);
    assert_eq!(items.len(), 4);
    assert_eq!(commands.labels().len(), 1);
    let undo = commands.undo().unwrap();
    let Change::Batch(changes) = undo.change() else {
        panic!("expected batch")
    };
    assert_eq!(changes.len(), 7);
    assert!(matches!(changes[0], Change::RemoveCreated(task) if task == last));
    assert!(matches!(changes[1], Change::Complete(task,false) if task == id));
    assert!(matches!(changes[2], Change::RestoreCompletion(task,Some(_)) if task == id));
    assert!(
        matches!(changes[3], Change::UndoOccurrence(task,child) if task == id && child == next)
    );
    assert!(
        matches!(&changes[4], Change::Details(_,title,notes,tags) if title=="Middle" && notes=="private" && tags=="abc")
    );
    assert!(matches!(changes[6], Change::RemoveCreated(task) if task == first));
    commands.apply(undo.execute(&db).unwrap(), &mut items, &mut projects);
    assert!(!commands.can_undo());
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Original");
    assert!(!items[0].done && items[0].completed_on.is_none());
    assert_eq!(store::load(&db).unwrap().len(), 1);
}

#[test]
fn missing_targets_fail_without_writes_and_noops_skip_history() {
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
    let mut commands = Commands::default();
    let mut items = store::commit(&db, create("Existing")).unwrap().items;
    let mut projects = vec![];
    let id = items[0].id;
    for change in [
        Change::Priority(-1, true),
        Change::Organise(-1, true, false),
        Change::Batch(vec![create("Rollback"), Change::Complete(-1, true)]),
        Change::Batch(vec![Change::Batch(vec![])]),
        Change::RemoveCreated(id),
    ] {
        assert!(
            PreparedCommand::new(change, &items, &projects, day())
                .execute(&db)
                .is_err()
        );
    }
    for change in [
        Change::Complete(id, false),
        Change::Batch(vec![
            Change::Priority(id, false),
            Change::Complete(id, false),
        ]),
    ] {
        let saved = PreparedCommand::new(change, &items, &projects, day())
            .execute(&db)
            .unwrap();
        assert!(saved.outcomes().iter().all(|o| !o.changed));
        commands.apply(saved, &mut items, &mut projects);
    }
    assert!(!commands.can_undo());
    assert_eq!(store::load(&db).unwrap().len(), 1);
}

#[test]
fn entries_keep_their_own_time_through_undo() {
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
    let mut commands = Commands::default();
    let (mut items, mut projects) = (vec![], vec![]);
    for (title, made) in [("A", at(9, 0)), ("A", at(10, 30)), ("B", at(11, 45))] {
        let saved = PreparedCommand::new(create(title), &items, &projects, day())
            .execute(&db)
            .unwrap();
        commands.apply_at(saved, made, &mut items, &mut projects);
    }
    assert_eq!(
        commands.timed_labels().collect::<Vec<_>>(),
        [
            ("Created · B", at(11, 45)),
            ("Created · A", at(10, 30)),
            ("Created · A", at(9, 0)),
        ]
    );
    let undo = commands.undo().unwrap().execute(&db).unwrap();
    commands.apply_at(undo, at(12, 0), &mut items, &mut projects);
    assert_eq!(times(&commands), [at(10, 30), at(9, 0)]);
}

/// A profile edited the way the desktop does it, to record what each command
/// adds to Undo.
struct Desk {
    _root: tempfile::TempDir,
    db: Database,
    commands: Commands,
    items: Vec<Item>,
    projects: Vec<Project>,
}

type State = (Vec<Item>, Vec<Project>, Vec<String>);

impl Desk {
    /// Board 1 holds Parent and its children First and Second. Daily repeats,
    /// Done was completed on 2 January and Loose has no date or board.
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let db = store::open(root.path(), false, day()).unwrap();
        let mut desk = Self {
            _root: root,
            db,
            commands: Commands::default(),
            items: vec![],
            projects: vec![],
        };
        desk.write(Change::Project(1, Some("Research".into())));
        desk.write(Change::Layout(1, workflow(2), vec![]));
        for (title, lane, parent, column) in [
            ("Parent", Horizon::Week, None, Some(0)),
            ("First", Horizon::Today, Some("Parent"), Some(1)),
            ("Second", Horizon::Today, Some("Parent"), Some(3)),
            ("Daily", Horizon::Today, None, None),
            ("Done", Horizon::Today, None, None),
            ("Loose", Horizon::Inbox, None, None),
        ] {
            let repeat = if title == "Daily" {
                Repeat::Daily
            } else {
                Repeat::Off
            };
            desk.write(Change::Create {
                title: title.into(),
                place: Placement::new(lane, day()),
                parent: parent.map(|title| desk.id(title)),
                schedule: Schedule {
                    repeat,
                    ..Default::default()
                },
                project: column.map(|column| (1, Some(column))),
            });
        }
        let done = desk.id("Done");
        desk.write(Change::Complete(done, true));
        desk.db
            .with_connection(|c| {
                c.execute(
                    "UPDATE completion_days SET day='2026-01-02' WHERE task=?1",
                    [done],
                )
            })
            .unwrap();
        desk.items = store::load(&desk.db).unwrap();
        desk
    }

    fn id(&self, title: &str) -> i64 {
        self.items.iter().find(|i| i.title == title).unwrap().id
    }

    /// Change the data without adding to Undo.
    fn write(&mut self, change: Change) {
        store::commit(&self.db, change)
            .unwrap()
            .update(&mut self.items, &mut self.projects);
    }

    fn run(&mut self, change: Change) -> rusqlite::Result<Vec<OperationOutcome>> {
        let command = PreparedCommand::new(change, &self.items, &self.projects, day());
        let committed = command.execute(&self.db)?;
        let outcomes = committed.outcomes().to_vec();
        self.commands
            .apply(committed, &mut self.items, &mut self.projects);
        Ok(outcomes)
    }

    fn undo(&mut self) {
        let committed = self.commands.undo().unwrap().execute(&self.db).unwrap();
        self.commands
            .apply(committed, &mut self.items, &mut self.projects);
    }

    fn state(&self) -> State {
        let (items, projects) = store::read_snapshot(&self.db, true).unwrap();
        let mut notes: Vec<_> = store::load_period_notes(&self.db)
            .unwrap()
            .into_iter()
            .map(|(place, text)| format!("{place:?} {text}"))
            .collect();
        notes.sort();
        (items, projects, notes)
    }

    /// Run a change and compare its label and inverse. Tasks appear by title,
    /// and a generated occurrence as `next`.
    fn record(&mut self, change: Change, label: &str, inverse: &str) {
        let count = self.commands.labels().len();
        let titles = |items: &[Item]| -> Vec<_> {
            items
                .iter()
                .map(|i| (i.id.to_string(), i.title.clone()))
                .collect()
        };
        let mut names = titles(&self.items);
        let outcomes = self.run(change).unwrap_or_else(|e| panic!("{label}: {e}"));
        names.extend(titles(&self.items));
        assert_eq!(self.commands.labels().len(), count + 1, "{label}");
        assert_eq!(self.commands.labels().next(), Some(label));
        let mut shown = show(self.commands.undo().unwrap().change());
        for next in outcomes.iter().filter_map(|o| o.occurrence) {
            shown = shown.replace(&next.to_string(), "next");
        }
        for (id, title) in names {
            shown = shown.replace(&id, &title);
        }
        assert_eq!(shown, inverse, "{label}");
    }

    /// Also check that Undo brings every task, board and note back.
    fn check(&mut self, change: Change, label: &str, inverse: &str) {
        let before = self.state();
        self.record(change, label, inverse);
        assert!(self.state() != before, "{label}");
        self.undo();
        assert!(self.state() == before, "{label}");
    }

    fn rejects(&mut self, change: Change, expected: rusqlite::Error) {
        let before = self.state();
        let shown = show(&change);
        let count = self.commands.labels().len();
        assert_eq!(self.run(change).unwrap_err(), expected, "{shown}");
        assert!(self.state() == before, "{shown}");
        assert_eq!(self.commands.labels().len(), count, "{shown}");
    }
}

fn show(change: &Change) -> String {
    let list = |ids: &[i64]| {
        let ids: Vec<_> = ids.iter().map(i64::to_string).collect();
        format!("[{}]", ids.join(", "))
    };
    let place = |place: &Placement| format!("{:?} {}", place.lane, place.date);
    match change {
        Change::Batch(changes) => {
            let changes: Vec<_> = changes.iter().map(show).collect();
            format!("[{}]", changes.join("; "))
        }
        Change::PeriodNote(at, old, new) => format!("PeriodNote({}, {old:?}, {new:?})", place(at)),
        Change::Priority(id, on) => format!("Priority({id}, {on})"),
        Change::Order(ids) => format!("Order({})", list(ids)),
        Change::Email(email, ..) => format!("Email({:?})", email.title),
        Change::Create { title, .. } => format!("Create({title:?})"),
        Change::Complete(id, done) => format!("Complete({id}, {done})"),
        Change::RestoreCompletion(id, on) => match on {
            Some(on) => format!("RestoreCompletion({id}, {on})"),
            None => format!("RestoreCompletion({id}, None)"),
        },
        Change::Details(id, title, notes, tags) => {
            format!("Details({id}, {title:?}, {notes:?}, {tags:?})")
        }
        Change::Edit(id, title, at, s) => format!(
            "Edit({id}, {title:?}, {}, {:?} +{} {:?} {:?})",
            place(at),
            s.repeat,
            s.extra_days,
            s.anchor,
            s.block
        ),
        Change::RemoveCreated(id) => format!("RemoveCreated({id})"),
        Change::Delete(id) => format!("Delete({id})"),
        Change::Restore(id, children) => format!("Restore({id}, {})", list(children)),
        Change::Link(id, Some(parent)) => format!("Link({id}, {parent})"),
        Change::Link(id, None) => format!("Link({id}, None)"),
        Change::Assign(id, to) => format!("Assign({id}, {to:?})"),
        Change::Layout(id, columns, cards) => {
            let columns: Vec<_> = columns.iter().map(|c| c.name.as_str()).collect();
            format!("Layout({id}, {columns:?}, {cards:?})")
        }
        Change::Deadline(id, date) => match date {
            Some(date) => format!("Deadline({id}, {date})"),
            None => format!("Deadline({id}, None)"),
        },
        Change::Project(id, name) => format!("Project({id}, {name:?})"),
        Change::Start(board, ..) => format!("Start({:?})", board.name),
        Change::UndoStart(id, tasks) => format!("UndoStart({id}, {})", list(tasks)),
        Change::Organise(id, favourite, archived) => {
            format!("Organise({id}, {favourite}, {archived})")
        }
        Change::UndoOccurrence(id, next) => format!("UndoOccurrence({id}, {next})"),
    }
}

fn week() -> Placement {
    Placement::new(Horizon::Week, day())
}

fn start(id: i64, name: &str, template: bool) -> Change {
    let steps: Vec<_> = [("Outline", None), ("Draft", Some(0))]
        .into_iter()
        .map(|(title, parent)| Step {
            title: format!("{name} {title}"),
            lane: Horizon::Week,
            parent,
            column: 1,
        })
        .collect();
    let board = Project {
        id,
        name: name.into(),
        style: 2,
        columns: workflow(2),
        favourite: false,
        archived: false,
        template: template.then(|| steps.clone()),
    };
    Change::Start(board, steps, day())
}

fn edit(id: i64, title: &str, lane: Horizon) -> Change {
    Change::Edit(
        id,
        title.into(),
        Placement::new(lane, day()),
        Schedule::default(),
    )
}

#[test]
fn task_changes_record_a_label_and_an_inverse() {
    let mut desk = Desk::new();
    let id = |title| desk.id(title);
    let (parent, first, second, daily, loose) = (
        id("Parent"),
        id("First"),
        id("Second"),
        id("Daily"),
        id("Loose"),
    );
    desk.write(Change::Priority(first, true));
    desk.write(Change::Details(
        first,
        "First".into(),
        "Old note".into(),
        "old".into(),
    ));
    desk.write(Change::Deadline(second, Some(day())));
    let span = Schedule {
        extra_days: 2,
        ..Default::default()
    };
    let morning = Schedule {
        repeat: Repeat::Daily,
        block: Some((540, 600)),
        ..Default::default()
    };
    for (id, title, schedule) in [(second, "Second", span), (daily, "Daily", morning)] {
        let today = Placement::new(Horizon::Today, day());
        desk.write(Change::Edit(id, title.into(), today, schedule));
    }
    for (change, label, inverse) in [
        (
            Change::Priority(parent, true),
            "Starred · Parent",
            "Priority(Parent, false)",
        ),
        (
            Change::Priority(first, false),
            "Unstarred · First",
            "Priority(First, true)",
        ),
        (
            Change::Details(first, "Other".into(), "New note".into(), "new".into()),
            "Edited · First",
            r#"Details(First, "First", "Old note", "old")"#,
        ),
        (
            edit(first, "Other", Horizon::Month),
            "Renamed · Other",
            r#"Edit(First, "First", Today 2026-01-05, Off +0 None None)"#,
        ),
        (
            edit(second, "Second", Horizon::Month),
            "Rescheduled · Second",
            r#"Edit(Second, "Second", Today 2026-01-05, Off +2 None None)"#,
        ),
        (
            edit(daily, "Daily", Horizon::Week),
            "Rescheduled · Daily",
            r#"Edit(Daily, "Daily", Today 2026-01-05, Daily +0 None Some((540, 600)))"#,
        ),
        // An undated task has no period, so its inverse holds today's date.
        (
            edit(loose, "Loose", Horizon::Year),
            "Rescheduled · Loose",
            r#"Edit(Loose, "Loose", Inbox 2026-01-05, Off +0 None None)"#,
        ),
        (
            Change::Link(first, None),
            "Changed parent · First",
            "Link(First, Parent)",
        ),
        (
            Change::Link(loose, Some(first)),
            "Changed parent · Loose",
            "Link(Loose, None)",
        ),
        (
            Change::Assign(first, None),
            "Changed board or column · First",
            "Assign(First, Some((1, Some(1))))",
        ),
        (
            Change::Assign(loose, Some((1, None))),
            "Changed board or column · Loose",
            "Assign(Loose, None)",
        ),
        (
            Change::Deadline(first, Some(day())),
            "Changed deadline · First",
            "Deadline(First, None)",
        ),
        (
            Change::Deadline(second, None),
            "Changed deadline · Second",
            "Deadline(Second, 2026-01-05)",
        ),
        (
            Change::Order(vec![second, parent, first]),
            "Reordered 3 tasks",
            "Order([Parent, First, Second])",
        ),
        (
            Change::Create {
                title: "Fresh".into(),
                place: week(),
                parent: Some(parent),
                schedule: Schedule::default(),
                project: Some((1, None)),
            },
            "Created · Fresh",
            "RemoveCreated(Fresh)",
        ),
        (
            Change::Email(
                Email {
                    title: "Invitation".into(),
                    notes: "Please review".into(),
                },
                week(),
                Schedule::default(),
                None,
            ),
            "Imported email · Invitation",
            "RemoveCreated(Invitation)",
        ),
    ] {
        desk.check(change, label, inverse);
    }
}

#[test]
fn completion_changes_record_a_label_and_an_inverse() {
    let mut desk = Desk::new();
    let id = |title| desk.id(title);
    let (first, daily, done) = (id("First"), id("Daily"), id("Done"));
    desk.check(
        Change::Complete(first, true),
        "Completed · First",
        "Complete(First, false)",
    );
    desk.check(
        Change::Complete(daily, true),
        "Completed · Daily",
        "UndoOccurrence(Daily, next)",
    );
    desk.check(
        Change::Complete(done, false),
        "Reopened · Done",
        "RestoreCompletion(Done, 2026-01-02)",
    );
    // Older profiles have completed tasks without a day.
    desk.db
        .with_connection(|c| c.execute("DELETE FROM completion_days", []))
        .unwrap();
    desk.items = store::load(&desk.db).unwrap();
    desk.check(
        Change::Complete(done, false),
        "Reopened · Done",
        "RestoreCompletion(Done, None)",
    );
    // Completing a repeating task again reuses the occurrence it has.
    desk.write(Change::Complete(daily, true));
    desk.write(Change::Complete(daily, false));
    desk.check(
        Change::Complete(daily, true),
        "Completed · Daily",
        "Complete(Daily, false)",
    );
}

#[test]
fn deletion_records_the_children_that_undo_links_again() {
    let mut desk = Desk::new();
    let id = |title| desk.id(title);
    let (parent, first, second) = (id("Parent"), id("First"), id("Second"));
    desk.check(
        Change::Delete(first),
        "Moved to Trash · First",
        "Restore(First, [])",
    );
    desk.check(
        Change::Delete(parent),
        "Moved to Trash · Parent",
        "Restore(Parent, [First, Second])",
    );
    // Children are listed in the order the user gave them.
    desk.write(Change::Order(vec![second, first]));
    desk.check(
        Change::Delete(parent),
        "Moved to Trash · Parent",
        "Restore(Parent, [Second, First])",
    );
    // A child already in Trash is linked again by the store instead.
    desk.write(Change::Delete(first));
    desk.check(
        Change::Delete(parent),
        "Moved to Trash · Parent",
        "Restore(Parent, [Second])",
    );
    let before = desk.state();
    desk.run(Change::Restore(first, vec![])).unwrap();
    assert_eq!(
        desk.commands.labels().next(),
        Some("Restored task from Trash")
    );
    assert_eq!(
        show(desk.commands.undo().unwrap().change()),
        format!("Delete({first})")
    );
    desk.undo();
    assert!(desk.state() == before);
}

#[test]
fn board_changes_record_a_label_and_an_inverse() {
    let mut desk = Desk::new();
    let second = desk.id("Second");
    let columns = r#"["To do", "In progress", "Review", "Done"]"#;
    for (change, label, inverse) in [
        (
            Change::Project(2, Some("New".into())),
            "Saved board · New",
            "Project(2, None)".to_owned(),
        ),
        (
            Change::Project(1, Some("Renamed".into())),
            "Saved board · Renamed",
            r#"Project(1, Some("Research"))"#.into(),
        ),
        (
            Change::Project(1, None),
            "Removed board · Research",
            r#"Project(1, Some("Research"))"#.into(),
        ),
        (
            Change::Organise(1, true, true),
            "Updated board · Research",
            "Organise(1, false, false)".into(),
        ),
        // Cards of removed columns move to the first one, and Undo returns them.
        (
            Change::Layout(1, workflow(2)[..1].to_vec(), vec![]),
            "Edited columns · Research",
            format!("Layout(1, {columns}, [(First, 1), (Second, 3)])"),
        ),
        (
            Change::Layout(1, workflow(2).into_iter().rev().collect(), vec![]),
            "Edited columns · Research",
            format!("Layout(1, {columns}, [])"),
        ),
        (
            start(3, "Plan", false),
            "Created board · Plan",
            "UndoStart(3, [Plan Outline, Plan Draft])".into(),
        ),
        (
            start(3, "Plan", true),
            "Created board · Plan",
            "UndoStart(3, [])".into(),
        ),
    ] {
        desk.check(change, label, &inverse);
    }
    // A card in Trash finds a remaining column when it is restored.
    desk.write(Change::Delete(second));
    desk.check(
        Change::Layout(1, workflow(2)[..1].to_vec(), vec![]),
        "Edited columns · Research",
        &format!("Layout(1, {columns}, [(First, 1)])"),
    );
}

#[test]
fn a_period_note_is_undone_to_the_text_carried_in_the_change() {
    let mut desk = Desk::new();
    let note = |old: &str, new: &str| Change::PeriodNote(week(), old.into(), new.into());
    desk.check(
        note("", "Plan"),
        "Edited note · 5 Jan – 11 Jan",
        r#"PeriodNote(Week 2026-01-05, "Plan", "")"#,
    );
    desk.write(note("", "Plan"));
    desk.check(
        note("Plan", ""),
        "Edited note · 5 Jan – 11 Jan",
        r#"PeriodNote(Week 2026-01-05, "", "Plan")"#,
    );
    desk.record(
        note("Stale", "Newer"),
        "Edited note · 5 Jan – 11 Jan",
        r#"PeriodNote(Week 2026-01-05, "Newer", "Stale")"#,
    );
}

#[test]
fn batches_record_one_label_and_their_inverses_in_reverse() {
    let mut desk = Desk::new();
    let id = |title| desk.id(title);
    let (parent, first, second, daily, done, loose) = (
        id("Parent"),
        id("First"),
        id("Second"),
        id("Daily"),
        id("Done"),
        id("Loose"),
    );
    let tagged = |id, title: &str| Change::Details(id, title.into(), String::new(), "tag".into());
    for (changes, label, inverse) in [
        (
            vec![Change::Priority(first, true)],
            "Starred · First",
            "[Priority(First, false)]",
        ),
        (
            vec![
                Change::Complete(first, true),
                Change::Complete(daily, true),
                Change::Complete(done, true),
            ],
            "Completed · 3 tasks",
            "[UndoOccurrence(Daily, next); Complete(First, false)]",
        ),
        (
            vec![Change::Complete(done, false), Change::Complete(first, true)],
            "Completed · 2 tasks",
            "[Complete(First, false); RestoreCompletion(Done, 2026-01-02)]",
        ),
        (
            vec![tagged(first, "First"), tagged(second, "Second")],
            "Tagged · 2 tasks",
            r#"[Details(Second, "Second", "", ""); Details(First, "First", "", "")]"#,
        ),
        (
            vec![
                edit(first, "First", Horizon::Week),
                edit(loose, "Loose", Horizon::Week),
            ],
            "Scheduled · 2 tasks",
            concat!(
                r#"[Edit(Loose, "Loose", Inbox 2026-01-05, Off +0 None None); "#,
                r#"Edit(First, "First", Today 2026-01-05, Off +0 None None)]"#
            ),
        ),
        (
            vec![
                Change::Link(loose, Some(parent)),
                Change::Assign(loose, Some((1, Some(2)))),
                Change::Deadline(loose, Some(day())),
                create("Fresh"),
                Change::Email(
                    Email {
                        title: "Invitation".into(),
                        notes: String::new(),
                    },
                    week(),
                    Schedule::default(),
                    None,
                ),
            ],
            "Updated · 5 tasks",
            concat!(
                "[RemoveCreated(Invitation); RemoveCreated(Fresh); Deadline(Loose, None); ",
                "Assign(Loose, None); Link(Loose, None)]"
            ),
        ),
        // Dropping a card moves it and then places it.
        (
            vec![
                Change::Assign(second, Some((1, Some(1)))),
                Change::Order(vec![second, first]),
            ],
            "Changed board or column · Second",
            "[Order([First, Second]); Assign(Second, Some((1, Some(3))))]",
        ),
        (
            vec![
                Change::Order(vec![second, first]),
                Change::Order(vec![second, first, parent]),
            ],
            "Reordered 2 tasks",
            "[Order([Parent, Second, First]); Order([First, Second])]",
        ),
        (
            vec![Change::Delete(first), Change::Delete(loose)],
            "Moved to Trash · 2 tasks",
            "[Restore(Loose, []); Restore(First, [])]",
        ),
    ] {
        desk.check(Change::Batch(changes), label, inverse);
    }
}

#[test]
fn a_batch_deleting_a_parent_restores_its_links_in_either_order() {
    let mut desk = Desk::new();
    let id = |title| desk.id(title);
    let (parent, first) = (id("Parent"), id("First"));
    for (ids, inverse) in [
        (
            [parent, first],
            "[Restore(First, []); Restore(Parent, [First, Second])]",
        ),
        (
            [first, parent],
            "[Restore(Parent, [Second]); Restore(First, [])]",
        ),
    ] {
        desk.check(
            Change::Batch(ids.into_iter().map(Change::Delete).collect()),
            "Moved to Trash · 2 tasks",
            inverse,
        );
    }
}

#[test]
fn a_batch_delete_is_forgotten_when_a_child_arrives_changed() {
    let mut desk = Desk::new();
    let (parent, second, loose) = (desk.id("Parent"), desk.id("Second"), desk.id("Loose"));
    desk.run(Change::Batch(vec![
        Change::Delete(parent),
        Change::Delete(loose),
    ]))
    .unwrap();
    desk.commands.forget(&Received {
        tasks: vec![second],
        ..Default::default()
    });
    assert!(!desk.commands.can_undo());
}

#[test]
fn batches_undo_board_note_and_trash_changes() {
    let mut desk = Desk::new();
    let (first, loose) = (desk.id("First"), desk.id("Loose"));
    desk.write(Change::Delete(loose));
    let changes = vec![
        Change::Priority(first, true),
        Change::Organise(1, true, false),
        Change::Project(1, Some("Renamed".into())),
        Change::Project(1, Some("Again".into())),
        Change::Layout(1, workflow(2)[1..].to_vec(), vec![]),
        Change::PeriodNote(week(), String::new(), "Plan".into()),
        Change::Restore(loose, vec![]),
        create("Fresh"),
        start(3, "Plan", false),
        start(4, "Other", false),
        Change::Project(5, Some("Last".into())),
    ];
    desk.check(
        Change::Batch(changes),
        "Updated · 11 tasks",
        &[
            "[Project(5, None)",
            "UndoStart(4, [Other Outline, Other Draft])",
            "UndoStart(3, [Plan Outline, Plan Draft])",
            "RemoveCreated(Fresh)",
            "Delete(Loose)",
            r#"PeriodNote(Week 2026-01-05, "Plan", "")"#,
            r#"Layout(1, ["To do", "In progress", "Review", "Done"], [(Parent, 0)])"#,
            r#"Project(1, Some("Renamed"))"#,
            r#"Project(1, Some("Research"))"#,
            "Organise(1, false, false)",
            "Priority(First, false)]",
        ]
        .join("; "),
    );
}

#[test]
fn nested_batches_and_undo_only_changes_are_rejected() {
    let mut desk = Desk::new();
    let id = |title| desk.id(title);
    let (first, daily) = (id("First"), id("Daily"));
    desk.write(Change::Complete(daily, true));
    let next = desk.items.last().unwrap().id;
    desk.write(start(3, "Plan", true));
    for change in [
        Change::RestoreCompletion(first, None),
        Change::RemoveCreated(first),
        Change::UndoOccurrence(daily, next),
        Change::UndoStart(3, vec![]),
    ] {
        desk.rejects(change.clone(), rusqlite::Error::InvalidQuery);
        desk.rejects(
            Change::Batch(vec![Change::Priority(first, true), change]),
            rusqlite::Error::InvalidQuery,
        );
    }
    desk.rejects(
        Change::Batch(vec![
            Change::Priority(first, true),
            Change::Batch(vec![Change::Complete(first, true)]),
        ]),
        rusqlite::Error::InvalidQuery,
    );
}

#[test]
fn missing_targets_and_invalid_values_leave_no_history() {
    use rusqlite::Error::{InvalidQuery, QueryReturnedNoRows};
    let mut desk = Desk::new();
    let id = |title| desk.id(title);
    let (parent, first, loose) = (id("Parent"), id("First"), id("Loose"));
    desk.write(Change::Project(2, Some("Removed".into())));
    desk.write(Change::Project(2, None));
    desk.write(Change::Delete(loose));
    // A missing task, a task in Trash, a missing board and a removed one.
    for id in [-1, loose] {
        for change in [
            Change::Priority(id, true),
            Change::Complete(id, true),
            Change::Details(id, "A".into(), String::new(), String::new()),
            edit(id, "A", Horizon::Week),
            Change::Delete(id),
            Change::Link(id, None),
            Change::Link(first, Some(id)),
            Change::Assign(id, None),
            Change::Deadline(id, Some(day())),
            Change::Order(vec![first, id]),
        ] {
            desk.rejects(change.clone(), QueryReturnedNoRows);
            desk.rejects(
                Change::Batch(vec![Change::Priority(parent, true), change]),
                QueryReturnedNoRows,
            );
        }
    }
    for id in [-1, 2] {
        for change in [
            Change::Project(id, None),
            Change::Organise(id, true, false),
            Change::Layout(id, workflow(0), vec![]),
        ] {
            desk.rejects(change, QueryReturnedNoRows);
        }
    }
    for (change, error) in [
        (Change::Restore(-1, vec![]), QueryReturnedNoRows),
        (Change::Restore(first, vec![]), QueryReturnedNoRows),
        (Change::Assign(first, Some((-1, None))), QueryReturnedNoRows),
        (Change::Link(parent, Some(first)), InvalidQuery),
        (Change::Order(vec![first, first]), InvalidQuery),
        (Change::Layout(1, vec![], vec![]), InvalidQuery),
        (
            Change::PeriodNote(
                Placement::new(Horizon::Year, day()),
                String::new(),
                "Plan".into(),
            ),
            InvalidQuery,
        ),
    ] {
        desk.rejects(change, error);
    }
}

#[test]
fn changes_without_an_effect_leave_no_history() {
    let mut desk = Desk::new();
    let id = |title| desk.id(title);
    let (parent, first, done) = (id("Parent"), id("First"), id("Done"));
    let same = vec![
        Change::Priority(first, false),
        Change::Complete(first, false),
        Change::Complete(done, true),
        Change::Details(first, "First".into(), String::new(), String::new()),
        edit(first, "First", Horizon::Today),
        Change::Link(first, Some(parent)),
        Change::Assign(first, Some((1, Some(1)))),
        Change::Deadline(first, None),
        Change::Order(vec![parent, first]),
        Change::Order(vec![]),
        Change::Project(1, Some("Research".into())),
        Change::Organise(1, false, false),
        Change::PeriodNote(week(), String::new(), " ".into()),
        Change::Batch(vec![]),
    ];
    let before = desk.state();
    let tasks = Change::Batch(same[..10].to_vec());
    for change in same.into_iter().chain([tasks]) {
        let shown = show(&change);
        let outcomes = desk.run(change).unwrap();
        assert!(outcomes.iter().all(|o| !o.changed), "{shown}");
        assert!(!desk.commands.can_undo(), "{shown}");
    }
    assert!(desk.state() == before);
}
