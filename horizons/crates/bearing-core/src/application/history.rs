use crate::domain::{Change, Item, Project};
use crate::store;
use chrono::{NaiveDate, NaiveDateTime};
use rusqlite::{Connection, Error, Result, Transaction};

pub(super) struct Entry {
    pub label: String,
    pub inverse: Change,
    /// Local time the change was made, or last saved for merged text edits.
    pub at: NaiveDateTime,
}

pub(super) enum Pending {
    Pop(usize),
    Single(Option<Change>, String),
    Batch(NaiveDate, String),
}

pub(super) enum Update {
    Pop(usize),
    Push { label: String, inverse: Change },
    Unchanged,
}

impl Pending {
    pub(super) fn execute(
        self,
        tx: &Transaction<'_>,
        change: Change,
        completion_day: Option<NaiveDate>,
    ) -> Result<(store::Saved, Update)> {
        let mut inverses = Vec::new();
        let mut pending = self;
        let day = if matches!(pending, Self::Pop(_)) {
            None
        } else {
            completion_day
        };
        let mut saved = store::execute_in_observing(tx, change, true, day, |c, op| {
            // Only effective writes reach this callback. For a batch, take the
            // inverse after all preceding edits and before this one.
            match &mut pending {
                Self::Pop(_) => (),
                Self::Single(inverse, _) => inverses.push(inverse.take()),
                Self::Batch(today, _) => inverses.push(batch_inverse(c, op, *today)?),
            }
            Ok(())
        })?;
        let (label, batch) = match pending {
            Self::Pop(count) => return Ok((saved, Update::Pop(count))),
            Self::Single(_, label) => (label, false),
            Self::Batch(_, label) => (label, true),
        };

        // Only changed operations have an inverse. Resolve generated IDs by
        // position, since the same task can be completed twice in one batch.
        let changed = saved.outcomes.iter().filter(|o| o.changed);
        if changed.clone().count() != inverses.len() {
            return Err(Error::InvalidQuery);
        }
        let mut resolved = Vec::with_capacity(inverses.len());
        for (inverse, outcome) in inverses.into_iter().zip(changed) {
            resolved.push(match (inverse, outcome.occurrence) {
                (Some(Change::Complete(id, false)), Some(next)) => Change::UndoOccurrence(id, next),
                (Some(change), _) => change,
                (None, _) => match saved.started.take() {
                    Some((board, items)) => Change::UndoStart(board, items),
                    None => Change::RemoveCreated(outcome.created.ok_or(Error::InvalidQuery)?),
                },
            });
        }
        if resolved.is_empty() {
            return Ok((saved, Update::Unchanged));
        }
        let inverse = if batch {
            resolved.reverse();
            Change::Batch(resolved)
        } else {
            resolved.pop().ok_or(Error::InvalidQuery)?
        };
        Ok((saved, Update::Push { label, inverse }))
    }
}

fn batch_inverse(c: &Connection, change: &Change, today: NaiveDate) -> Result<Option<Change>> {
    let id = match change {
        Change::Priority(id, _)
        | Change::Details(id, ..)
        | Change::Edit(id, ..)
        | Change::Assign(id, _)
        | Change::Link(id, _)
        | Change::Complete(id, _)
        | Change::Deadline(id, _) => *id,
        Change::Create { .. } | Change::Email(..) => return Ok(None),
        // The delete operation records all affected children in deleted_links.
        Change::Delete(id) => return Ok(Some(Change::Restore(*id, vec![]))),
        // A board drop moves a card and places it in one batch.
        Change::Order(_) => {
            let items = store::read_items(c, None)?;
            return Snapshot {
                items: &items,
                projects: &[],
                today,
            }
            .inverse(change);
        }
        _ => return Err(Error::InvalidQuery),
    };
    let items = store::read_items(c, Some(id))?;
    Snapshot {
        items: &items,
        projects: &[],
        today,
    }
    .inverse(change)
}

pub(super) struct Snapshot<'a> {
    pub items: &'a [Item],
    pub projects: &'a [Project],
    pub today: NaiveDate,
}

impl Snapshot<'_> {
    fn item(&self, id: i64) -> Result<&Item> {
        self.items
            .iter()
            .find(|i| i.id == id)
            .ok_or(Error::QueryReturnedNoRows)
    }

    fn project(&self, id: i64) -> Result<&Project> {
        self.projects
            .iter()
            .find(|p| p.id == id)
            .ok_or(Error::QueryReturnedNoRows)
    }

    fn describe(&self, change: &Change) -> Result<String> {
        let task = |verb: &str, id| -> Result<String> {
            Ok(format!("{verb} · {}", self.item(id)?.title))
        };
        Ok(match change {
            Change::Batch(changes) => {
                // Placing the moved task is part of the same step, not a second task.
                if let [moved, Change::Order(_)] = changes.as_slice() {
                    return self.describe(moved);
                }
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
            Change::Priority(id, on) => task(if *on { "Starred" } else { "Unstarred" }, *id)?,
            Change::Order(ids) => format!("Reordered {} tasks", ids.len()),
            Change::Email(email, ..) => format!("Imported email · {}", email.title),
            Change::Create { title, .. } => format!("Created · {title}"),
            Change::Complete(id, done) => task(if *done { "Completed" } else { "Reopened" }, *id)?,
            Change::Details(id, ..) => task("Edited", *id)?,
            Change::Edit(id, title, ..) if *title != self.item(*id)?.title => {
                format!("Renamed · {title}")
            }
            Change::Edit(id, ..) => task("Rescheduled", *id)?,
            Change::Delete(id) => task("Moved to Trash", *id)?,
            Change::Restore(..) => "Restored task from Trash".into(),
            Change::Link(id, _) => task("Changed parent", *id)?,
            Change::Assign(id, _) => task("Changed board or column", *id)?,
            Change::Deadline(id, _) => task("Changed deadline", *id)?,
            Change::Layout(id, ..) => format!("Edited columns · {}", self.project(*id)?.name),
            Change::Project(_, Some(name)) => format!("Saved board · {name}"),
            Change::Project(id, None) => format!("Removed board · {}", self.project(*id)?.name),
            Change::Start(board, ..) => format!("Created board · {}", board.name),
            Change::Organise(id, ..) => format!("Updated board · {}", self.project(*id)?.name),
            Change::RestoreCompletion(..)
            | Change::RemoveCreated(_)
            | Change::UndoOccurrence(..)
            | Change::UndoStart(..) => return Err(Error::InvalidQuery),
        })
    }

    pub(super) fn prepare(&self, change: &Change) -> Result<Pending> {
        if let Change::Batch(changes) = change {
            if changes.iter().any(|c| matches!(c, Change::Batch(_))) {
                return Err(Error::InvalidQuery);
            }
            return Ok(Pending::Batch(self.today, self.describe(change)?));
        }
        Ok(Pending::Single(
            self.inverse(change)?,
            self.describe(change)?,
        ))
    }

    fn inverse(&self, change: &Change) -> Result<Option<Change>> {
        let inverse = match change {
            Change::Batch(_) => return Err(Error::InvalidQuery),
            Change::PeriodNote(place, old, new) => {
                Change::PeriodNote(*place, new.clone(), old.clone())
            }
            Change::Priority(id, _) => Change::Priority(*id, self.item(*id)?.priority),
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
                let item = self.item(*id)?;
                Change::Details(
                    *id,
                    item.title.clone(),
                    item.notes.clone(),
                    item.tags.clone(),
                )
            }
            Change::Organise(id, ..) => {
                let board = self.project(*id)?;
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
            Change::Link(id, _) => Change::Link(*id, self.item(*id)?.parent),
            Change::Assign(id, _) => {
                let item = self.item(*id)?;
                Change::Assign(*id, item.project.map(|b| (b, item.column)))
            }
            Change::Deadline(id, _) => Change::Deadline(*id, self.item(*id)?.deadline),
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
                Change::Layout(*id, self.project(*id)?.columns.clone(), restore)
            }
            Change::Project(id, _) => Change::Project(
                *id,
                self.projects
                    .iter()
                    .find(|p| p.id == *id)
                    .map(|p| p.name.clone()),
            ),
            Change::Complete(id, _) => {
                let item = self.item(*id)?;
                if item.done {
                    Change::RestoreCompletion(*id, item.completed_on)
                } else {
                    Change::Complete(*id, false)
                }
            }
            Change::Edit(id, ..) => {
                let old = self.item(*id)?;
                Change::Edit(
                    *id,
                    old.title.clone(),
                    old.placement(self.today),
                    old.schedule,
                )
            }
            Change::Email(..) | Change::Create { .. } | Change::Start(..) => {
                return Ok(None);
            }
            Change::RestoreCompletion(..)
            | Change::RemoveCreated(_)
            | Change::UndoOccurrence(..)
            | Change::UndoStart(..) => {
                return Err(Error::InvalidQuery);
            }
        };
        Ok(Some(inverse))
    }
}
