use crate::domain::{Change, Item, Project};
use crate::store;
use chrono::NaiveDate;

// Prepare from the current view, then change history only after SQLite commits.
// New IDs for tasks, occurrences and boards are only available after the save.
pub(super) struct Entry {
    pub label: String,
    pub inverse: Change,
}

pub(super) enum Pending {
    Pop(usize),
    Push(Change, String),
    Generated(String),
}

impl Pending {
    pub(super) fn apply(self, history: &mut Vec<Entry>, saved: &mut store::Saved) {
        match self {
            Self::Pop(count) => {
                history.truncate(history.len() - count);
            }
            Self::Generated(label) => {
                if let Some((board, items)) = saved.started.take() {
                    history.push(Entry {
                        label,
                        inverse: Change::UndoStart(board, items),
                    });
                } else if let Some(id) = saved.created {
                    history.push(Entry {
                        label,
                        inverse: Change::RemoveCreated(id),
                    });
                }
            }
            Self::Push(change, label) => {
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
                history.push(Entry { label, inverse });
            }
        }
    }
}

pub(super) struct Snapshot<'a> {
    pub items: &'a [Item],
    pub projects: &'a [Project],
    pub today: NaiveDate,
}

impl Snapshot<'_> {
    fn item(&self, id: i64) -> &Item {
        self.items
            .iter()
            .find(|i| i.id == id)
            .expect("visible item")
    }

    fn project(&self, id: i64) -> &Project {
        self.projects
            .iter()
            .find(|p| p.id == id)
            .expect("visible board")
    }

    fn describe(&self, change: &Change) -> String {
        let task = |verb: &str, id| format!("{verb} · {}", self.item(id).title);
        match change {
            Change::Batch(changes) => {
                let verb = match changes.first() {
                    Some(Change::Delete(_)) => "Moved to Trash",
                    Some(Change::Complete(..)) => "Completed",
                    Some(Change::Details(..)) => "Tagged",
                    Some(Change::Edit(..)) => "Scheduled",
                    _ => "Updated",
                };
                if changes.len() == 1 {
                    return self.describe(&changes[0]);
                }
                format!("{verb} · {} tasks", changes.len())
            }
            Change::PeriodNote(place, ..) => {
                format!("Edited note · {}", place.lane.subtitle(place.date))
            }
            Change::Priority(id, on) => task(if *on { "Starred" } else { "Unstarred" }, *id),
            Change::Order(ids) => format!("Reordered {} tasks", ids.len()),
            Change::Email(email, ..) => format!("Imported email · {}", email.title),
            Change::Create { title, .. } => format!("Created · {title}"),
            Change::Complete(id, done) => task(if *done { "Completed" } else { "Reopened" }, *id),
            Change::Details(id, ..) => task("Edited", *id),
            Change::Edit(id, title, ..) if *title != self.item(*id).title => {
                format!("Renamed · {title}")
            }
            Change::Edit(id, ..) => task("Rescheduled", *id),
            Change::Delete(id) => task("Moved to Trash", *id),
            Change::Restore(..) => "Restored task from Trash".into(),
            Change::Link(id, _) => task("Changed parent", *id),
            Change::Assign(id, _) => task("Changed board or column", *id),
            Change::Deadline(id, _) => task("Changed deadline", *id),
            Change::Layout(id, ..) => format!("Edited columns · {}", self.project(*id).name),
            Change::Project(_, Some(name)) => format!("Saved board · {name}"),
            Change::Project(id, None) => format!("Removed board · {}", self.project(*id).name),
            Change::Start(board, ..) => format!("Created board · {}", board.name),
            Change::Organise(id, ..) => format!("Updated board · {}", self.project(*id).name),
            Change::RestoreCompletion(..)
            | Change::RemoveCreated(_)
            | Change::UndoOccurrence(..)
            | Change::UndoStart(..) => unreachable!("inverse only"),
        }
    }

    pub(super) fn inverse(&self, change: &Change) -> Pending {
        let inverse = match change {
            Change::Batch(changes) => Change::Batch(
                changes
                    .iter()
                    .rev()
                    .map(|c| match self.inverse(c) {
                        Pending::Push(inverse, _) => inverse,
                        _ => unreachable!("batch actions only edit existing tasks"),
                    })
                    .collect(),
            ),
            Change::PeriodNote(place, old, new) => {
                Change::PeriodNote(*place, new.clone(), old.clone())
            }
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
                    old.placement(self.today),
                    old.schedule,
                )
            }
            Change::Email(..) | Change::Create { .. } | Change::Start(..) => {
                return Pending::Generated(self.describe(change));
            }
            Change::RestoreCompletion(..)
            | Change::RemoveCreated(_)
            | Change::UndoOccurrence(..)
            | Change::UndoStart(..) => {
                unreachable!("only undo can submit a saved inverse")
            }
        };
        Pending::Push(inverse, self.describe(change))
    }
}
