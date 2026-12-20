use super::*;

// Prepare from the current view, then change history only after SQLite commits.
// New IDs for tasks, occurrences and boards are only available after the save.
pub(super) enum Pending {
    Pop,
    Push(Change),
    Generated,
}

impl Pending {
    pub(super) fn apply(self, history: &mut Vec<Change>, saved: &mut store::Saved) {
        match self {
            Self::Pop => {
                history.pop();
            }
            Self::Generated => {
                if let Some((board, items)) = saved.started.take() {
                    history.push(Change::UndoStart(board, items));
                } else if let Some(id) = saved.created {
                    history.push(Change::RemoveCreated(id));
                }
            }
            Self::Push(change) => {
                let inverse = match (change, saved.created) {
                    (Change::Batch(mut changes), _) => {
                        for change in &mut changes {
                            if let Change::Complete(id, false) = *change
                                && let Some(next) = saved.occurrences.get(&id)
                            {
                                *change = Change::UndoOccurrence(id, *next);
                            }
                        }
                        Change::Batch(changes)
                    }
                    (Change::Complete(id, false), Some(next)) => Change::UndoOccurrence(id, next),
                    (other, _) => other,
                };
                history.push(inverse);
            }
        }
    }
}

impl Board {
    pub(super) fn undo_last(&mut self, cx: &mut Context<Self>) {
        if !self.busy
            && self.panel.is_none()
            && let Some(change) = self.undo.last().cloned()
        {
            self.commit(change, Pending::Pop, cx)
        }
    }

    pub(super) fn prepare_undo(&self, change: &Change) -> Pending {
        let inverse = match change {
            Change::Batch(changes) => Change::Batch(
                changes
                    .iter()
                    .rev()
                    .map(|c| match self.prepare_undo(c) {
                        Pending::Push(inverse) => inverse,
                        _ => unreachable!("batch actions only edit existing tasks"),
                    })
                    .collect(),
            ),
            Change::Priority(id, _) => Change::Priority(*id, self.item(*id).priority),
            Change::Order(ids) => {
                let set: std::collections::HashSet<_> = ids.iter().copied().collect();
                Change::Order(
                    self.items
                        .iter()
                        .filter(|i| set.contains(&i.id))
                        .map(|i| i.id)
                        .collect(),
                )
            }
            Change::Details(id, ..) => {
                let item = self.item(*id);
                Change::Details(
                    *id,
                    item.title.clone(),
                    item.notes.clone(),
                    item.tags.clone(),
                )
            }
            Change::Organise(id, ..) => {
                let board = self.project(*id);
                Change::Organise(*id, board.favourite, board.archived)
            }
            Change::Restore(id, _) => Change::Delete(*id),
            Change::Delete(id) => Change::Restore(
                *id,
                self.items
                    .iter()
                    .filter(|i| i.parent == Some(*id))
                    .map(|i| i.id)
                    .collect(),
            ),
            Change::Link(id, _) => Change::Link(*id, self.item(*id).parent),
            Change::Assign(id, _) => {
                let item = self.item(*id);
                Change::Assign(*id, item.project.map(|b| (b, item.column)))
            }
            Change::Deadline(id, _) => Change::Deadline(*id, self.item(*id).deadline),
            Change::Layout(id, columns, _) => {
                let restore = self
                    .items
                    .iter()
                    .filter(|i| i.project == Some(*id))
                    .filter_map(|item| {
                        let old = item.column?;
                        (!columns.iter().any(|c| c.id == old)).then_some((item.id, old))
                    })
                    .collect();
                Change::Layout(*id, self.project(*id).columns.clone(), restore)
            }
            Change::Project(id, _) => Change::Project(
                *id,
                self.projects
                    .iter()
                    .find(|p| p.id == *id)
                    .map(|p| p.name.clone()),
            ),
            Change::Complete(id, _) => {
                let item = self.item(*id);
                if item.done {
                    Change::RestoreCompletion(*id, item.completed_on)
                } else {
                    Change::Complete(*id, false)
                }
            }
            Change::Edit(id, ..) => {
                let old = self.item(*id);
                Change::Edit(
                    *id,
                    old.title.clone(),
                    old.placement(today_date()),
                    old.schedule,
                )
            }
            Change::Email(..) | Change::Create { .. } | Change::Start(..) => {
                return Pending::Generated;
            }
            Change::RestoreCompletion(..)
            | Change::RemoveCreated(_)
            | Change::UndoOccurrence(..)
            | Change::UndoStart(..) => {
                unreachable!("only undo can submit a saved inverse")
            }
        };
        Pending::Push(inverse)
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn history_tracks_successful_saves_and_generated_ids() {
    let mut app = TestAppContext::single();
    let root = std::env::temp_dir().join(format!("undo-test-{}", mini_todo_core::ids::new_id()));
    let day = today_date();
    let db = Arc::new(store::open(&root, false, day).unwrap());
    app.update(gpui_kit::init);
    let window = app.add_window(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    let mut step = |action: &dyn Fn(&mut Board, &mut Context<Board>)| {
        window
            .update(&mut app, |board, _, cx| {
                assert!(!board.busy);
                action(board, cx);
            })
            .unwrap();
        app.run_until_parked();
    };
    let schedule = Schedule {
        repeat: Repeat::Weekly,
        block: Some((540, 600)),
        anchor: None,
    };
    step(&|b, cx| {
        b.create_task(
            "Review".into(),
            Placement::new(Horizon::Today, day),
            None,
            schedule,
            cx,
        )
    });
    step(&|b, cx| {
        assert_eq!(b.undo.len(), 1);
        b.write(Change::Complete(b.items[0].id, true), cx);
    });
    step(&|b, cx| {
        assert_eq!(b.items.len(), 2);
        assert_eq!(b.undo.len(), 2);
        // Invalid board assignment must not replace the undo for completion.
        b.write(Change::Assign(b.items[0].id, Some((-1, None))), cx);
    });
    step(&|b, cx| {
        assert!(b.error.is_some());
        assert_eq!(b.undo.len(), 2);
        b.undo_last(cx);
    });
    step(&|b, cx| {
        assert_eq!(b.items.len(), 1);
        assert!(!b.items[0].done);
        b.write(b.items[0].move_to(Placement::new(Horizon::Inbox, day)), cx);
    });
    step(&|b, cx| {
        assert_eq!(b.items[0].schedule, Schedule::default());
        b.undo_last(cx);
    });
    step(&|b, cx| {
        assert_eq!(b.items[0].schedule, schedule);
        assert_eq!(b.items[0].period, Some(day));
        b.undo_last(cx);
    });
    step(&|b, cx| {
        assert!(b.items.is_empty() && b.undo.is_empty());
        let board = Project {
            id: 10,
            name: "Work".into(),
            style: 0,
            columns: store::workflow(0),
            favourite: false,
            archived: false,
            template: None,
        };
        let card = store::Step {
            title: "Card".into(),
            lane: Horizon::Inbox,
            column: board.columns[0].id,
            parent: None,
        };
        b.write(Change::Start(board, vec![card], day), cx);
    });
    step(&|b, cx| {
        assert_eq!(b.projects.len(), 1);
        assert_eq!(b.items.len(), 1);
        b.undo_last(cx);
    });
    step(&|b, _| {
        assert!(b.projects.is_empty() && b.items.is_empty() && b.undo.is_empty());
    });
    app.quit();
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn undo_reopen_preserves_history_without_firing_a_repeat() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Arc::new(store::open(dir.path(), true, day).unwrap());
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app
        .add_window(|w, cx| Board::new(db.clone(), store::load(&db).unwrap(), vec![], true, w, cx));
    let id = store::load(&db).unwrap()[0].id;
    store::commit(&db, Change::Complete(id, true)).unwrap();
    for previous in [Some(day - Duration::days(1)), None] {
        db.with_connection(|c| {
            c.execute("DELETE FROM completion_days WHERE task=?1", [id])?;
            if let Some(date) = previous {
                c.execute(
                    "INSERT INTO completion_days VALUES(?1,?2)",
                    (id, date.to_string()),
                )?;
            }
            c.execute(
                "UPDATE placements SET lane=0,period=?1,cadence=1 WHERE item=?2",
                (day.to_string(), id),
            )?;
            Ok(())
        })
        .unwrap();
        let before = store::load(&db).unwrap();
        let count = before.len();
        win.update(&mut app, |b, _, cx| {
            b.items = before;
            b.write(Change::Complete(id, false), cx);
        })
        .unwrap();
        app.run_until_parked();
        win.update(&mut app, |b, _, cx| {
            assert!(!b.item(id).done);
            b.undo_last(cx)
        })
        .unwrap();
        app.run_until_parked();
        let after = store::load(&db).unwrap();
        assert_eq!(after.len(), count);
        assert!(after[0].done);
        assert_eq!(after[0].completed_on, previous);
    }
}
