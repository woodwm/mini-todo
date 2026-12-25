use crate::domain::{Change, Item, Placement};
use crate::store;
use crate::sync::Received;
use chrono::{NaiveDate, NaiveDateTime};
use rusqlite::{Connection, Error, OptionalExtension, Result, Transaction};
use std::collections::HashSet;

pub(super) struct Entry {
    pub label: String,
    pub inverse: Change,
    /// Local time the change was made, or last saved for merged text edits.
    pub at: NaiveDateTime,
}

/// Something an entry would write to.
#[derive(PartialEq, Eq, Hash)]
enum Touched {
    Task(i64),
    Board(i64),
    Period(Placement),
    Order,
}

/// Undoing an entry must not overwrite what another device changed. An older
/// entry may rely on a dropped one for the same item, so it goes too.
pub(super) fn forget(history: &mut Vec<Entry>, received: &Received) {
    let mut changed: HashSet<_> = received.tasks.iter().copied().map(Touched::Task).collect();
    changed.extend(received.boards.iter().copied().map(Touched::Board));
    changed.extend(received.period_notes.iter().copied().map(Touched::Period));
    if received.reordered {
        changed.insert(Touched::Order);
    }
    let mut kept = Vec::with_capacity(history.len());
    while let Some(entry) = history.pop() {
        let mut touched = Vec::new();
        touch(&entry.inverse, &mut touched);
        if touched.iter().any(|t| changed.contains(t)) {
            changed.extend(touched);
        } else {
            kept.push(entry);
        }
    }
    kept.reverse();
    *history = kept;
}

fn touch(change: &Change, touched: &mut Vec<Touched>) {
    use Touched::{Board, Order, Period, Task};
    match change {
        Change::Batch(changes) => changes.iter().for_each(|c| touch(c, touched)),
        Change::PeriodNote(place, ..) => touched.push(Period(place.period_start())),
        Change::Order(ids) => {
            touched.push(Order);
            touched.extend(ids.iter().copied().map(Task));
        }
        Change::Priority(id, _)
        | Change::Complete(id, _)
        | Change::RestoreCompletion(id, _)
        | Change::Details(id, ..)
        | Change::Edit(id, ..)
        | Change::RemoveCreated(id)
        | Change::Delete(id)
        | Change::Deadline(id, _) => touched.push(Task(*id)),
        Change::Restore(id, children) => {
            touched.push(Task(*id));
            touched.extend(children.iter().copied().map(Task));
        }
        Change::Link(id, parent) => {
            touched.push(Task(*id));
            touched.extend(parent.map(Task));
        }
        Change::Assign(id, board) => {
            touched.push(Task(*id));
            touched.extend(board.map(|(board, _)| Board(board)));
        }
        Change::Layout(id, _, tasks) => {
            touched.push(Board(*id));
            touched.extend(tasks.iter().map(|(task, _)| Task(*task)));
        }
        Change::Project(id, _) | Change::Organise(id, ..) => touched.push(Board(*id)),
        Change::Start(board, ..) => touched.push(Board(board.id)),
        Change::UndoStart(id, tasks) => {
            touched.push(Board(*id));
            touched.extend(tasks.iter().copied().map(Task));
        }
        Change::UndoOccurrence(id, next) => touched.extend([Task(*id), Task(*next)]),
        // These make new tasks, so no other device can know them yet.
        Change::Email(..) | Change::Create { .. } => {}
    }
}

pub(super) enum Pending {
    /// Undo this many entries.
    Pop(usize),
    /// Add an entry. An undated task's inverse holds this date.
    Record(NaiveDate),
}

pub(super) enum Update {
    Pop(usize),
    Push { label: String, inverse: Change },
    Unchanged,
}

/// What undoes one operation, as far as it is known before the write.
enum Inverse {
    Known(Change),
    /// Remove the task that the operation creates.
    Created,
    /// Remove the board that the operation creates, with its tasks.
    Started,
}

impl Pending {
    pub(super) fn execute(
        self,
        tx: &Transaction<'_>,
        change: Change,
        given: store::Given,
    ) -> Result<(store::Saved, Update)> {
        let today = match self {
            Self::Pop(count) => {
                let given = store::Given::default();
                let saved = store::execute_in_observing(tx, change, true, given, |_, _| Ok(()))?;
                return Ok((saved, Update::Pop(count)));
            }
            Self::Record(today) => today,
        };
        let batch = matches!(change, Change::Batch(_));
        let operations = match &change {
            Change::Batch(changes) => changes.as_slice(),
            single => std::slice::from_ref(single),
        };
        if !operations.iter().all(recordable) {
            return Err(Error::InvalidQuery);
        }
        // Labels name tasks and boards as they were before the first write.
        let label = describe(tx, &change)?;
        let mut inverses = Vec::new();
        let mut saved = store::execute_in_observing(tx, change, true, given, |c, op| {
            // Only effective writes reach this callback. In a batch, that is
            // after all preceding edits and before this one.
            inverses.push(inverse(c, op, today)?);
            Ok(())
        })?;

        // Only changed operations have an inverse. Resolve generated IDs by
        // position, since the same task can be completed twice in one batch.
        let mut started = std::mem::take(&mut saved.started).into_iter();
        let changed = saved.outcomes.iter().filter(|o| o.changed);
        if changed.clone().count() != inverses.len() {
            return Err(Error::InvalidQuery);
        }
        let mut resolved = Vec::with_capacity(inverses.len());
        for (inverse, outcome) in inverses.into_iter().zip(changed) {
            resolved.push(match (inverse, outcome.occurrence) {
                (Inverse::Known(Change::Complete(id, false)), Some(next)) => {
                    Change::UndoOccurrence(id, next)
                }
                (Inverse::Known(change), _) => change,
                (Inverse::Created, _) => {
                    Change::RemoveCreated(outcome.created.ok_or(Error::InvalidQuery)?)
                }
                (Inverse::Started, _) => {
                    let (board, tasks) = started.next().ok_or(Error::InvalidQuery)?;
                    Change::UndoStart(board, tasks)
                }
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

/// Batches cannot be nested, and the changes that only Undo makes have no
/// inverse of their own.
fn recordable(change: &Change) -> bool {
    !matches!(
        change,
        Change::Batch(_)
            | Change::RestoreCompletion(..)
            | Change::RemoveCreated(_)
            | Change::UndoOccurrence(..)
            | Change::UndoStart(..)
    )
}

fn task_title(c: &Connection, id: i64) -> Result<String> {
    c.query_row(
        "SELECT title FROM placements JOIN todos ON id=item WHERE item=?1 AND removed=0",
        [id],
        |r| r.get(0),
    )
}

fn board_name(c: &Connection, id: i64) -> Result<String> {
    c.query_row(
        "SELECT name FROM projects WHERE id=?1 AND name IS NOT NULL",
        [id],
        |r| r.get(0),
    )
}

fn describe(c: &Connection, change: &Change) -> Result<String> {
    let task =
        |verb: &str, id| -> Result<String> { Ok(format!("{verb} · {}", task_title(c, id)?)) };
    Ok(match change {
        Change::Batch(changes) => {
            // Placing the moved task is part of the same step, not a second task.
            if let [only] | [only, Change::Order(_)] = changes.as_slice() {
                return describe(c, only);
            }
            let verb = match changes.first() {
                Some(Change::Delete(_)) => "Moved to Trash",
                Some(Change::Complete(..)) => "Completed",
                Some(Change::Details(..)) => "Tagged",
                Some(Change::Edit(..)) => "Scheduled",
                _ => "Updated",
            };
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
        Change::Edit(id, title, ..) => {
            let old = task_title(c, *id)?;
            if *title == old {
                format!("Rescheduled · {old}")
            } else {
                format!("Renamed · {title}")
            }
        }
        Change::Delete(id) => task("Moved to Trash", *id)?,
        Change::Restore(..) => "Restored task from Trash".into(),
        Change::Link(id, _) => task("Changed parent", *id)?,
        Change::Assign(id, _) => task("Changed board or column", *id)?,
        Change::Deadline(id, _) => task("Changed deadline", *id)?,
        Change::Layout(id, ..) => format!("Edited columns · {}", board_name(c, *id)?),
        Change::Project(_, Some(name)) => format!("Saved board · {name}"),
        Change::Project(id, None) => format!("Removed board · {}", board_name(c, *id)?),
        Change::Start(board, ..) => format!("Created board · {}", board.name),
        Change::Organise(id, ..) => format!("Updated board · {}", board_name(c, *id)?),
        Change::RestoreCompletion(..)
        | Change::RemoveCreated(_)
        | Change::UndoOccurrence(..)
        | Change::UndoStart(..) => return Err(Error::InvalidQuery),
    })
}

/// Read what an effective operation is about to replace. The caller has checked
/// that its targets exist and that it changes something.
fn inverse(c: &Connection, change: &Change, today: NaiveDate) -> Result<Inverse> {
    let item = |id| -> Result<Item> {
        store::queries::query_items(c, Some(id), false)?
            .pop()
            .ok_or(Error::QueryReturnedNoRows)
    };
    Ok(Inverse::Known(match change {
        Change::Email(..) | Change::Create { .. } => return Ok(Inverse::Created),
        Change::Start(..) => return Ok(Inverse::Started),
        Change::PeriodNote(place, old, new) => Change::PeriodNote(*place, new.clone(), old.clone()),
        Change::Priority(id, on) => Change::Priority(*id, !on),
        Change::Order(ids) => {
            let mut position = c.prepare("SELECT sort_order FROM todos WHERE id=?1")?;
            let mut order = ids
                .iter()
                .map(|id| Ok((position.query_row([id], |r| r.get::<_, i64>(0))?, *id)))
                .collect::<Result<Vec<_>>>()?;
            order.sort_unstable();
            Change::Order(order.into_iter().map(|(_, id)| id).collect())
        }
        Change::Details(id, ..) => c.query_row(
            "SELECT title,notes,tags FROM placements JOIN todos ON id=item WHERE item=?1",
            [id],
            |r| Ok(Change::Details(*id, r.get(0)?, r.get(1)?, r.get(2)?)),
        )?,
        Change::Organise(id, ..) => c.query_row(
            "SELECT favourite,archived FROM projects WHERE id=?1",
            [id],
            |r| Ok(Change::Organise(*id, r.get(0)?, r.get(1)?)),
        )?,
        Change::Restore(id, _) => Change::Delete(*id),
        Change::Delete(id) => {
            let children = c
                .prepare(
                    "SELECT item FROM placements JOIN todos ON id=item
                     WHERE parent=?1 AND removed=0 ORDER BY sort_order,id",
                )?
                .query_map([id], |r| r.get(0))?
                .collect::<Result<_>>()?;
            Change::Restore(*id, children)
        }
        Change::Link(id, _) => Change::Link(*id, item(*id)?.parent),
        Change::Assign(id, _) => {
            let item = item(*id)?;
            Change::Assign(*id, item.project.map(|b| (b, item.column)))
        }
        Change::Deadline(id, _) => Change::Deadline(*id, item(*id)?.deadline),
        Change::Layout(id, columns, _) => {
            let mut cards = c
                .prepare(
                    "SELECT item,board_column FROM placements JOIN todos ON id=item
                     WHERE project=?1 AND removed=0 AND board_column IS NOT NULL
                     ORDER BY sort_order,id",
                )?
                .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<Vec<(i64, i64)>>>()?;
            cards.retain(|(_, old)| !columns.iter().any(|c| c.id == *old));
            Change::Layout(*id, store::queries::project(c, *id)?.columns, cards)
        }
        Change::Project(id, _) => {
            // A new board has no row yet, and a removed one has no name.
            let name = c
                .query_row("SELECT name FROM projects WHERE id=?1", [id], |r| r.get(0))
                .optional()?
                .flatten();
            Change::Project(*id, name)
        }
        Change::Complete(id, true) => Change::Complete(*id, false),
        Change::Complete(id, false) => Change::RestoreCompletion(*id, item(*id)?.completed_on),
        Change::Edit(id, ..) => {
            let old = item(*id)?;
            let place = old.placement(today);
            Change::Edit(*id, old.title, place, old.schedule)
        }
        Change::Batch(_)
        | Change::RestoreCompletion(..)
        | Change::RemoveCreated(_)
        | Change::UndoOccurrence(..)
        | Change::UndoStart(..) => return Err(Error::InvalidQuery),
    }))
}
