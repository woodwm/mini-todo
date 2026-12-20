//! Transaction-local checks for mutations shared by the desktop and service.
use crate::domain::{Change, Horizon, Schedule};
use crate::store;
use rusqlite::{Error, OptionalExtension, Result, Transaction};

#[derive(Default, Clone, Copy, Debug)]
pub struct OperationOutcome {
    pub changed: bool,
    pub created: Option<i64>,
    pub occurrence: Option<i64>,
}

fn require_task(tx: &Transaction<'_>, id: i64) -> Result<()> {
    tx.query_row(
        "SELECT 1 FROM placements WHERE item=?1 AND removed=0",
        [id],
        |_| Ok(()),
    )
}

fn require_board(tx: &Transaction<'_>, id: i64) -> Result<()> {
    tx.query_row(
        "SELECT 1 FROM projects WHERE id=?1 AND name IS NOT NULL",
        [id],
        |_| Ok(()),
    )
}

/// The document worker can check the same effective values without cloning the note.
pub(crate) fn details_changed(
    tx: &Transaction<'_>,
    id: i64,
    title: &str,
    notes: &str,
    tags: &str,
) -> Result<bool> {
    tx.query_row(
        "SELECT title<>?2 OR notes<>?3 OR tags<>?4 FROM placements JOIN todos ON id=item
             WHERE item=?1 AND removed=0",
        (id, title, notes, tags),
        |r| r.get(0),
    )
}

/// Check each operation immediately before executing it, so a later operation
/// in the same batch observes earlier writes. Missing targets are not no-ops.
pub(crate) fn should_apply(tx: &Transaction<'_>, change: &Change) -> Result<bool> {
    match change {
        Change::Complete(id, done) => tx.query_row(
            "SELECT completed<>?2 FROM placements JOIN todos ON id=item
             WHERE item=?1 AND removed=0",
            (id, done),
            |r| r.get(0),
        ),
        Change::Priority(id, flag) => tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM priorities WHERE item=?1)<>?2
             FROM placements WHERE item=?1 AND removed=0",
            (id, flag),
            |r| r.get(0),
        ),
        Change::Details(id, title, notes, tags) => details_changed(tx, *id, title, notes, tags),
        Change::Deadline(id, deadline) => tx.query_row(
            "SELECT deadline IS NOT ?2 FROM placements WHERE item=?1 AND removed=0",
            (id, deadline.map(|d| d.to_string())),
            |r| r.get(0),
        ),
        Change::Link(id, parent) => {
            if let Some(parent) = parent {
                require_task(tx, *parent)?;
            }
            tx.query_row(
                "SELECT parent IS NOT ?2 FROM placements WHERE item=?1 AND removed=0",
                (id, parent),
                |r| r.get(0),
            )
        }
        Change::Assign(id, target) => {
            // Undo can return a task to a deleted board whose columns still exist.
            let (project, column) = store::resolve_assignment(tx, *target)?;
            tx.query_row(
                "SELECT project IS NOT ?2 OR board_column IS NOT ?3
                 FROM placements WHERE item=?1 AND removed=0",
                (id, project, column),
                |r| r.get(0),
            )
        }
        Change::Edit(id, title, place, schedule) => {
            let item = store::read_items(tx, Some(*id))?
                .pop()
                .ok_or(Error::QueryReturnedNoRows)?;
            // Match set_schedule: moving out of Day discards timed and repeating fields.
            let effective = if place.lane == Horizon::Today {
                *schedule
            } else {
                Schedule::default()
            };
            Ok(item.title != *title || !place.matches(&item) || item.schedule != effective)
        }
        Change::Create {
            parent, project, ..
        } => {
            // The desktop inherits a parent's assignment even after its board
            // was deleted. Such a board still owns the original column rows.
            let inherited = if let Some(id) = parent {
                tx.query_row(
                    "SELECT project FROM placements WHERE item=?1 AND removed=0",
                    [id],
                    |r| r.get::<_, Option<i64>>(0),
                )?
            } else {
                None
            };
            if let Some((id, _)) = project
                && inherited != Some(*id)
            {
                require_board(tx, *id)?;
            }
            Ok(true)
        }
        Change::Email(_, _, _, project) => {
            if let Some((id, _)) = project {
                require_board(tx, *id)?;
            }
            Ok(true)
        }
        Change::Delete(id) | Change::RemoveCreated(id) | Change::RestoreCompletion(id, _) => {
            require_task(tx, *id)?;
            Ok(true)
        }
        Change::Restore(id, children) => {
            // During bulk undo children can still be in Trash until their own Restore runs.
            tx.query_row(
                "SELECT 1 FROM placements WHERE item=?1 AND removed=1",
                [id],
                |_| Ok(()),
            )?;
            for child in children {
                tx.query_row(
                    "SELECT 1 FROM placements WHERE item=?1",
                    [child],
                    |_| Ok(()),
                )?;
            }
            Ok(true)
        }
        Change::UndoOccurrence(id, next) => {
            require_task(tx, *id)?;
            tx.query_row(
                "SELECT 1 FROM placements WHERE item=?1 AND previous=?2 AND removed=0",
                (next, id),
                |_| Ok(true),
            )
        }
        Change::Order(ids) => {
            let mut positions = tx.prepare(
                "SELECT sort_order FROM placements JOIN todos ON item=id
                 WHERE item=?1 AND removed=0",
            )?;
            let mut previous = None;
            let mut reordered = false;
            let mut seen = std::collections::HashSet::new();
            for id in ids {
                if !seen.insert(id) {
                    return Err(Error::InvalidQuery);
                }
                let pos = positions.query_row([id], |r| r.get::<_, i64>(0))?;
                reordered |= previous.is_some_and(|last| last > pos);
                previous = Some(pos);
            }
            Ok(reordered)
        }
        Change::PeriodNote(place, _, text) => {
            if !matches!(place.lane, Horizon::Week | Horizon::Month) {
                return Err(Error::InvalidQuery);
            }
            // Old snapshots don't have the table until the first note is saved.
            if !tx
                .prepare("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='period_notes'")?
                .exists([])?
            {
                return Ok(!text.trim().is_empty());
            }
            let previous = tx
                .query_row(
                    "SELECT note FROM period_notes WHERE lane=?1 AND start=?2",
                    (place.lane as usize, place.period_start().date.to_string()),
                    |r| r.get::<_, String>(0),
                )
                .optional()?;
            Ok(previous.as_deref().unwrap_or_default() != text.trim())
        }
        Change::Organise(id, favourite, archived) => tx.query_row(
            "SELECT favourite<>?2 OR archived<>?3 FROM projects WHERE id=?1 AND name IS NOT NULL",
            (id, favourite, archived),
            |r| r.get(0),
        ),
        Change::Project(id, name) => {
            let existing = tx
                .query_row("SELECT name FROM projects WHERE id=?1", [id], |r| {
                    r.get::<_, Option<String>>(0)
                })
                .optional()?;
            match existing {
                Some(existing) => Ok(existing != *name),
                None if name.is_some() => Ok(true),
                None => Err(Error::QueryReturnedNoRows),
            }
        }
        Change::Layout(id, _, restore) => {
            require_board(tx, *id)?;
            for (task, _) in restore {
                require_task(tx, *task)?;
            }
            Ok(true)
        }
        Change::UndoStart(id, tasks) => {
            require_board(tx, *id)?;
            for task in tasks {
                require_task(tx, *task)?;
            }
            Ok(true)
        }
        Change::Start(..) => Ok(true),
        Change::Batch(_) => Err(Error::InvalidQuery),
    }
}
