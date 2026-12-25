use super::queries::{projects, read, read_items};
use crate::domain::{
    Change, Column, Horizon, Item, Placement, Project, Repeat, Schedule, workflow,
};
use crate::execution::{OperationOutcome, should_apply};
use chrono::{Datelike, NaiveDate};
use mini_todo_core::{Database, ids};
use rusqlite::{Connection, OptionalExtension, Result, Transaction};

/// What the host of a request decides instead of SQLite's clock and chance.
#[derive(Clone, Copy, Default)]
pub(crate) struct Given {
    pub completion_day: Option<NaiveDate>,
    /// The ID of the task that the change creates. The host checks that it is free.
    pub created: Option<i64>,
}

pub(super) fn insert(
    c: &Connection,
    title: &str,
    lane: Horizon,
    parent: Option<i64>,
    day: NaiveDate,
) -> Result<i64> {
    insert_as(c, None, title, lane, parent, day)
}

/// Create a task with a preferred ID. It gets another if that one is taken.
fn insert_as(
    c: &Connection,
    mut preferred: Option<i64>,
    title: &str,
    lane: Horizon,
    parent: Option<i64>,
    day: NaiveDate,
) -> Result<i64> {
    let next_id = || preferred.take().unwrap_or_else(ids::new_id);
    let id = ids::insert_with_fresh_id(next_id, |id| {
        c.execute("INSERT INTO todos(id,title,sort_order) SELECT ?1,?2,coalesce(max(sort_order),0)+1 FROM todos",(id,title))?;
        Ok(())
    })?;
    c.execute(
        "INSERT INTO placements(item,lane,period,parent) VALUES (?1,?2,?3,?4)",
        (
            id,
            lane as usize,
            lane.start(day).map(|d| d.to_string()),
            parent,
        ),
    )?;
    Ok(id)
}

pub(super) fn write_columns(c: &Connection, project: i64, columns: &[Column]) -> Result<()> {
    if columns.is_empty() {
        return Err(rusqlite::Error::InvalidQuery);
    }
    c.execute("DELETE FROM board_columns WHERE project=?1", [project])?;
    for (position, col) in columns.iter().enumerate() {
        c.execute(
            "INSERT INTO board_columns VALUES (?1,?2,?3,?4,?5,?6)",
            (
                project,
                col.id,
                position,
                &col.name,
                col.color,
                col.collapsed,
            ),
        )?;
    }
    Ok(())
}

pub(crate) fn resolve_assignment(
    c: &Connection,
    target: Option<(i64, Option<i64>)>,
) -> Result<(Option<i64>, Option<i64>)> {
    if let Some((board, target)) = target {
        let col=c.query_row("SELECT col FROM board_columns WHERE project=?1 AND (?2 IS NULL OR col=?2) ORDER BY position LIMIT 1",(board,target),|r|r.get::<_,i64>(0))?;
        Ok((Some(board), Some(col)))
    } else {
        Ok((None, None))
    }
}

fn assign(c: &Connection, item: i64, target: Option<(i64, Option<i64>)>) -> Result<()> {
    let (project, col) = resolve_assignment(c, target)?;
    c.execute(
        "UPDATE placements SET project=?1,board_column=?2 WHERE item=?3",
        (project, col, item),
    )?;
    Ok(())
}

fn update_title(c: &Connection, id: i64, title: &str) -> Result<()> {
    c.execute(
        "UPDATE todos SET title=?1,updated_at=datetime('now','localtime') WHERE id=?2",
        (title, id),
    )?;
    Ok(())
}

fn save_details(c: &Connection, id: i64, title: &str, notes: &str, tags: &str) -> Result<()> {
    update_title(c, id, title)?;
    c.execute(
        "UPDATE placements SET notes=?1,tags=?2 WHERE item=?3",
        (notes, tags, id),
    )?;
    Ok(())
}

// Autosave only touches the selected row. Navigation can flush it before
// opening a different editor without reloading or racing the whole board.
pub fn autosave(db: &Database, id: i64, title: &str, notes: &str, tags: &str) -> Result<()> {
    persist_document(db, id, title, notes, tags).map(drop)
}

pub(crate) fn persist_document(
    db: &Database,
    id: i64,
    title: &str,
    notes: &str,
    tags: &str,
) -> Result<OperationOutcome> {
    db.with_transaction(|tx| {
        let changed = crate::execution::details_changed(tx, id, title, notes, tags)?;
        if changed {
            save_details(tx, id, title, notes, tags)?;
        }
        Ok(OperationOutcome {
            changed,
            ..Default::default()
        })
    })
}

fn set_schedule(c: &Connection, id: i64, place: Placement, schedule: Schedule) -> Result<()> {
    let s = if place.lane == Horizon::Today {
        schedule
    } else {
        Schedule::default()
    };
    if s.extra_days > 0 {
        if !s.valid_span(place.date) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS task_spans(
            task INTEGER PRIMARY KEY REFERENCES placements(item) ON DELETE CASCADE,
            extra_days INTEGER NOT NULL CHECK(extra_days>0))",
        )?;
        c.execute(
            "INSERT OR REPLACE INTO task_spans VALUES(?1,?2)",
            (id, s.extra_days),
        )?;
    } else if super::queries::has_spans(c)? {
        c.execute("DELETE FROM task_spans WHERE task=?1", [id])?;
    }
    if s.block
        .is_some_and(|(start, end)| start >= end || end > 1440)
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    c.execute(
        "UPDATE placements SET cadence=?1,anchor=?2,starts=?3,ends=?4 WHERE item=?5",
        (
            s.repeat as usize,
            s.anchor,
            s.block.map(|b| b.0),
            s.block.map(|b| b.1),
            id,
        ),
    )?;
    Ok(())
}

fn remove_created(tx: &Connection, id: i64) -> Result<()> {
    tx.execute("DELETE FROM placements WHERE item=?1", [id])?;
    tx.execute("DELETE FROM todos WHERE id=?1", [id])?;
    Ok(())
}

fn can_link(tx: &Connection, id: i64, pid: i64) -> Result<bool> {
    tx.query_row("WITH RECURSIVE descendants(id) AS (
             SELECT ?1 UNION SELECT item FROM placements JOIN descendants ON parent=descendants.id
        ) SELECT EXISTS(SELECT 1 FROM placements WHERE item=?2 AND removed=0 AND item NOT IN descendants)",(id,pid),|r|r.get(0))
}
fn link(tx: &Connection, id: i64, parent: Option<i64>) -> Result<()> {
    if let Some(pid) = parent
        && !can_link(tx, id, pid)?
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    tx.execute(
        "UPDATE placements SET parent=?1 WHERE item=?2",
        (parent, id),
    )?;
    Ok(())
}

fn complete(tx: &Connection, id: i64, done: bool, day: Option<NaiveDate>) -> Result<Option<i64>> {
    let changed=tx.execute("UPDATE todos SET completed=?1, updated_at=datetime('now','localtime') WHERE id=?2 AND completed<>?1",(done,id))?;
    if changed == 0 {
        return Ok(None);
    }
    tx.execute_batch("CREATE TABLE IF NOT EXISTS completion_days(task INTEGER PRIMARY KEY REFERENCES todos(id) ON DELETE CASCADE, day TEXT NOT NULL)")?;
    if !done {
        tx.execute("DELETE FROM completion_days WHERE task=?1", [id])?;
        return Ok(None);
    }
    tx.execute(
        "INSERT OR REPLACE INTO completion_days SELECT id,coalesce(?2,date(updated_at)) FROM todos WHERE id=?1",
        (id, day.map(|d| d.to_string())),
    )?;
    let next=tx.query_row("SELECT title,period,cadence,anchor,parent FROM placements JOIN todos ON item=id
        WHERE item=?1 AND lane=0 AND cadence>0 AND removed=0 AND NOT EXISTS(SELECT 1 FROM placements WHERE previous=?1)",[id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,usize>(2)?,r.get::<_,Option<u32>>(3)?,r.get::<_,Option<i64>>(4)?))).optional()?;
    let Some((title, date, frequency, anchor, parent)) = next else {
        return Ok(None);
    };
    let day: NaiveDate = date.parse().map_err(|_| rusqlite::Error::InvalidQuery)?;
    let anchor = anchor.unwrap_or(day.day());
    let Some(date) = Repeat::ALL[frequency].next(day, anchor) else {
        return Ok(None);
    };
    let preferred = crate::sync::occurrence_id(tx, id)?;
    let child = insert_as(tx, preferred, &title, Horizon::Today, parent, date)?;
    tx.execute("UPDATE placements SET (project,board_column,cadence,starts,ends,notes,tags)=(SELECT project,board_column,cadence,starts,ends,notes,tags FROM placements WHERE item=?1),anchor=?2,previous=?1 WHERE item=?3",(id,anchor,child))?;
    Ok(Some(child))
}

pub struct Saved {
    incremental: bool,
    /// One result per requested operation, including skipped no-ops.
    pub outcomes: Vec<OperationOutcome>,
    pub items: Vec<Item>,
    pub projects: Vec<Project>,
    /// Latest task or email created, or the next occurrence for a standalone
    /// completion. Use outcomes for individual operations in a batch.
    pub created: Option<i64>,
    pub started: Option<(i64, Vec<i64>)>,
}

impl Saved {
    pub fn update(self, items: &mut Vec<Item>, projects: &mut Vec<Project>) {
        if !self.incremental {
            *items = self.items;
            *projects = self.projects;
            return;
        }
        for item in self.items {
            if let Some(old) = items.iter_mut().find(|old| old.id == item.id) {
                *old = item;
            } else {
                // New tasks and repeat occurrences are inserted at max(sort_order)+1.
                items.push(item);
            }
        }
    }
}

pub fn commit(db: &Database, change: Change) -> Result<Saved> {
    commit_inner(db, change, false)
}

// Keep the mutation, any next occurrence and the refreshed views in one transaction.
pub(super) fn commit_inner(db: &Database, change: Change, incremental: bool) -> Result<Saved> {
    db.with_transaction(|tx| {
        execute_in_observing(tx, change, incremental, Given::default(), |_, _| Ok(()))
    })
}

/// Service undo returns only receipt metadata. The desktop command path
/// still refreshes its view in the same transaction as the write.
pub(crate) fn apply_inverse(
    tx: &Transaction<'_>,
    inverse: Change,
) -> Result<Vec<OperationOutcome>> {
    Ok(write_operations(tx, inverse, Given::default(), |_, _| Ok(()))?.outcomes)
}

/// Observe each effective operation before it runs, including earlier changes
/// in the same transaction when computing its inverse.
pub(crate) fn execute_in_observing(
    tx: &Transaction<'_>,
    change: Change,
    incremental: bool,
    given: Given,
    before: impl FnMut(&Connection, &Change) -> Result<()>,
) -> Result<Saved> {
    // Structural operations, deletes and batches still need the full view.
    let mut refresh = match &change {
        Change::Priority(id, _)
        | Change::Details(id, ..)
        | Change::Edit(id, ..)
        | Change::Deadline(id, _)
        | Change::Assign(id, _) => Some(vec![*id]),
        Change::Complete(id, _) | Change::RestoreCompletion(id, _) => Some(vec![*id]),
        Change::Create { parent, .. } => Some(parent.iter().copied().collect()),
        Change::Email(..) | Change::PeriodNote(..) => Some(vec![]),
        _ => None,
    }
    .filter(|_| incremental);
    if let Some(ids) = &mut refresh
        && let Change::Complete(id, _) | Change::RestoreCompletion(id, _) = &change
        && let Some(parent) =
            tx.query_row("SELECT parent FROM placements WHERE item=?1", [id], |r| {
                r.get::<_, Option<i64>>(0)
            })?
    {
        ids.push(parent);
    }
    let Applied {
        outcomes,
        created,
        started,
    } = write_operations(tx, change, given, before)?;
    let incremental = refresh.is_some();
    let (items, projects) = if let Some(mut ids) = refresh {
        ids.extend(created);
        let mut items = Vec::with_capacity(ids.len());
        for id in ids {
            let row = read_items(tx, Some(id))?
                .pop()
                .ok_or(rusqlite::Error::QueryReturnedNoRows)?;
            items.push(row);
        }
        (items, Vec::new())
    } else {
        (read(tx)?, projects(tx)?)
    };
    Ok(Saved {
        incremental,
        outcomes,
        items,
        projects,
        created,
        started,
    })
}

struct Applied {
    outcomes: Vec<OperationOutcome>,
    created: Option<i64>,
    started: Option<(i64, Vec<i64>)>,
}

fn write_operations(
    tx: &Transaction<'_>,
    change: Change,
    given: Given,
    mut before: impl FnMut(&Connection, &Change) -> Result<()>,
) -> Result<Applied> {
    let mut created = None;
    let mut started = None;
    let (changes, batch) = match change {
        Change::Batch(changes) => (changes, true),
        one => (vec![one], false),
    };
    let mut outcomes = Vec::with_capacity(changes.len());
    for change in changes {
        let mut outcome = OperationOutcome {
            changed: should_apply(tx, &change)?,
            ..Default::default()
        };
        if !outcome.changed {
            outcomes.push(outcome);
            continue;
        }
        before(tx, &change)?;
        match change {
            Change::Batch(_) => return Err(rusqlite::Error::InvalidQuery),
            Change::PeriodNote(place, _, text) => {
                // Like completion_days, old snapshots have no table until first use.
                tx.execute_batch(
                    "CREATE TABLE IF NOT EXISTS period_notes(
                    lane INTEGER NOT NULL CHECK(lane IN (1,2)),
                    start TEXT NOT NULL, note TEXT NOT NULL, PRIMARY KEY(lane,start))",
                )?;
                let lane = place.lane as usize;
                let start = place.period_start().date.to_string();
                let text = text.trim();
                if text.is_empty() {
                    tx.execute(
                        "DELETE FROM period_notes WHERE lane=?1 AND start=?2",
                        (lane, start),
                    )?;
                } else {
                    tx.execute(
                        "INSERT OR REPLACE INTO period_notes(lane,start,note) VALUES(?1,?2,?3)",
                        (lane, start, text),
                    )?;
                }
            }
            Change::Priority(id, flag) => {
                if flag {
                    tx.execute("INSERT OR IGNORE INTO priorities(item) VALUES (?1)", [id])?;
                } else {
                    tx.execute("DELETE FROM priorities WHERE item=?1", [id])?;
                }
            }
            Change::Order(ids) => {
                // Reuse just these positions, leaving unrelated tasks in their own slots.
                let mut read = tx.prepare("SELECT sort_order FROM todos WHERE id=?1")?;
                let mut positions = ids
                    .iter()
                    .map(|id| read.query_row([id], |r| r.get::<_, i64>(0)))
                    .collect::<Result<Vec<_>>>()?;
                positions.sort_unstable();
                let mut update = tx.prepare("UPDATE todos SET sort_order=?1 WHERE id=?2")?;
                for (id, pos) in ids.into_iter().zip(positions) {
                    update.execute((pos, id))?;
                }
            }
            Change::Email(email, place, schedule, project) => {
                let id = insert(tx, &email.title, place.lane, None, place.date)?;
                tx.execute(
                    "UPDATE placements SET notes=?1 WHERE item=?2",
                    (email.notes, id),
                )?;
                if schedule != Schedule::default() {
                    set_schedule(tx, id, place, schedule)?;
                }
                assign(tx, id, project)?;
                outcome.created = Some(id);
                created = Some(id);
            }
            Change::Create {
                title,
                place,
                parent,
                schedule,
                project,
            } => {
                let id = insert_as(tx, given.created, &title, place.lane, parent, place.date)?;
                if schedule != Schedule::default() {
                    set_schedule(tx, id, place, schedule)?;
                }
                assign(tx, id, project)?;
                outcome.created = Some(id);
                created = Some(id);
            }
            Change::RemoveCreated(id) => remove_created(tx, id)?,
            Change::UndoOccurrence(id, next) => {
                remove_created(tx, next)?;
                complete(tx, id, false, None)?;
            }
            Change::Delete(id) => {
                // Keep links to already trashed children too. Two separate Undos can
                // restore the parent first and then bring those children back.
                tx.execute("INSERT OR REPLACE INTO deleted_links SELECT parent,item FROM placements WHERE parent=?1",[id])?;
                tx.execute("UPDATE placements SET parent=NULL WHERE parent=?1", [id])?;
                tx.execute("UPDATE placements SET removed=1 WHERE item=?1", [id])?;
            }
            Change::Restore(id, children) => {
                tx.execute("UPDATE placements SET removed=0 WHERE item=?1", [id])?;
                for child in children {
                    link(tx, child, Some(id))?;
                }
                {
                    let links=tx.prepare("SELECT child FROM deleted_links JOIN placements ON item=child WHERE owner=?1 AND parent IS NULL")?.query_map([id],|r|r.get::<_,i64>(0))?.collect::<Result<Vec<_>>>()?;
                    // The hierarchy may have changed while the task was in Trash.
                    for child in links {
                        if can_link(tx, child, id)? {
                            tx.execute(
                                "UPDATE placements SET parent=?1 WHERE item=?2",
                                (id, child),
                            )?;
                        }
                    }
                }
                tx.execute("DELETE FROM deleted_links WHERE owner=?1", [id])?;
                tx.execute("UPDATE placements SET board_column=(SELECT col FROM board_columns WHERE project=placements.project ORDER BY position LIMIT 1) WHERE item=?1 AND project IS NOT NULL AND NOT EXISTS(SELECT 1 FROM board_columns WHERE project=placements.project AND col=placements.board_column)",[id])?;
            }
            Change::Link(id, parent) => link(tx, id, parent)?,
            Change::Assign(id, target) => assign(tx, id, target)?,
            Change::Deadline(id, date) => {
                tx.execute(
                    "UPDATE placements SET deadline=?1 WHERE item=?2",
                    (date.map(|d| d.to_string()), id),
                )?;
            }
            Change::Layout(board, columns, restore) => {
                write_columns(tx, board, &columns)?;
                // Deleted columns release their cards into the first remaining column.
                tx.execute("UPDATE placements SET board_column=?2 WHERE project=?1 AND removed=0 AND
                    NOT EXISTS(SELECT 1 FROM board_columns WHERE project=?1 AND col=placements.board_column)",(board,columns[0].id))?;
                for (item, col) in restore {
                    assign(tx, item, Some((board, Some(col))))?;
                }
            }
            Change::Organise(id, favourite, archived) => {
                tx.execute(
                    "UPDATE projects SET favourite=?2, archived=?3 WHERE id=?1",
                    (id, favourite, archived),
                )?;
            }
            Change::Start(board, steps, date) => {
                tx.execute(
                    "INSERT INTO projects(id,name,style) VALUES (?1,?2,?3)",
                    (board.id, board.name, board.style),
                )?;
                write_columns(tx, board.id, &board.columns)?;
                let mut ids = Vec::new();
                if let Some(template) = board.template {
                    for (index, step) in template.iter().enumerate() {
                        tx.execute(
                            "INSERT INTO template_steps VALUES (?1,?2,?3,?4,?5,?6)",
                            (
                                board.id,
                                index,
                                &step.title,
                                step.lane as usize,
                                step.parent,
                                step.column,
                            ),
                        )?;
                    }
                } else {
                    // A user may have linked an older task to a newer parent.

                    for step in &steps {
                        let id = insert(tx, &step.title, step.lane, None, date)?;
                        assign(tx, id, Some((board.id, Some(step.column))))?;
                        ids.push(id);
                    }
                    for (id, step) in ids.iter().zip(steps) {
                        if let Some(index) = step.parent {
                            let parent = ids.get(index).ok_or(rusqlite::Error::InvalidQuery)?;
                            link(tx, *id, Some(*parent))?;
                        }
                    }
                }
                started = Some((board.id, ids));
            }
            Change::UndoStart(id, items) => {
                for item in items {
                    remove_created(tx, item)?;
                }
                tx.execute("DELETE FROM projects WHERE id=?1", [id])?;
            }
            Change::Project(id, name) => {
                let inserted = tx.execute(
                    "INSERT INTO projects(id,name) VALUES (?1,?2) ON CONFLICT(id) DO NOTHING",
                    (id, &name),
                )?;
                if inserted == 1 {
                    write_columns(tx, id, &workflow(0))?;
                } else {
                    tx.execute("UPDATE projects SET name=?2 WHERE id=?1", (id, name))?;
                }
            }
            Change::RestoreCompletion(id, day) => {
                // Undoing a reopen is not a new completion. Older profiles may
                // have no recorded day, and a repeat must not fire here.
                tx.execute("UPDATE todos SET completed=1 WHERE id=?1", [id])?;
                if let Some(day) = day {
                    tx.execute(
                        "INSERT OR REPLACE INTO completion_days(task,day) VALUES(?1,?2)",
                        (id, day.to_string()),
                    )?;
                }
            }
            Change::Complete(id, done) => {
                let next = complete(tx, id, done, given.completion_day)?;
                outcome.occurrence = next;
                if !batch {
                    created = next;
                }
            }
            Change::Details(id, title, notes, tags) => {
                save_details(tx, id, &title, &notes, &tags)?;
            }
            Change::Edit(id, title, place, schedule) => {
                update_title(tx, id, &title)?;
                let period = place.lane.start(place.date).map(|d| d.to_string());
                tx.execute(
                    "UPDATE placements SET lane=?1,period=?2 WHERE item=?3",
                    (place.lane as usize, period, id),
                )?;
                set_schedule(tx, id, place, schedule)?;
            }
        }
        outcomes.push(outcome);
    }
    Ok(Applied {
        outcomes,
        created,
        started,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operation_outcomes_follow_batch_order_and_observe_only_effective_changes() -> Result<()> {
        let root = tempfile::tempdir().unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let db = crate::store::open(root.path(), false, day).unwrap();
        let create = || Change::Create {
            title: "Repeat".into(),
            place: Placement::new(Horizon::Today, day),
            parent: None,
            project: None,
            schedule: Schedule {
                repeat: Repeat::Daily,
                ..Default::default()
            },
        };
        let id = commit(&db, create())?.created.unwrap();
        let mut observations = Vec::new();
        let saved = db.with_transaction(|tx| {
            let batch = Change::Batch(vec![
                Change::Complete(id, true),
                Change::Complete(id, true),
                create(),
                Change::Complete(id, false),
                Change::Complete(id, true),
            ]);
            execute_in_observing(tx, batch, false, Given::default(), |c, _| {
                observations.push(read_items(c, Some(id))?[0].done);
                Ok(())
            })
        })?;
        assert_eq!(observations, [false, true, true, false]);
        assert_eq!(saved.outcomes.len(), 5);
        let [first, skipped, created, reopened, completed_again] = &saved.outcomes[..] else {
            unreachable!()
        };
        assert!(first.changed && first.created.is_none());
        let next = first.occurrence.unwrap();
        assert_eq!(saved.items.len(), 3);
        assert!(
            saved
                .items
                .iter()
                .any(|i| i.id == next && i.period == day.succ_opt())
        );
        assert!(saved.items.iter().any(|i| i.id == id && i.done));
        assert!(!skipped.changed && skipped.occurrence.is_none() && skipped.created.is_none());
        assert!(created.changed && created.occurrence.is_none());
        assert!(created.created.is_some());
        assert_eq!(created.created, saved.created);
        assert_ne!(created.created, first.occurrence);
        assert!(reopened.changed && reopened.created.is_none() && reopened.occurrence.is_none());
        // Completing the same task again reuses its existing next occurrence.
        assert!(completed_again.changed);
        assert_eq!(completed_again.occurrence, None);
        assert_eq!(completed_again.created, None);
        Ok(())
    }
}
