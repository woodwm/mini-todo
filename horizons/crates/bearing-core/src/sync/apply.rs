//! Write a derived planner to the profile. Only rows that differ are touched,
//! so untouched tasks keep their revisions.
use super::{
    Error, Received, Result, order,
    register::{Book, Entity, Kind, Record},
    view::{View, When, get},
};
use crate::domain::{Horizon, Placement};
use chrono::NaiveDate;
use rusqlite::{Connection, params};
use std::collections::HashMap;

pub(super) fn write(c: &Connection, book: &Book, view: &View) -> Result<Received> {
    // The triggers must not take these writes for local edits.
    c.execute_batch(
        "UPDATE sync_state SET applying=1;
         PRAGMA defer_foreign_keys=ON;",
    )?;
    let result = write_all(c, book, view)?;
    c.execute_batch("UPDATE sync_state SET applying=0;")?;
    Ok(result)
}

fn write_all(c: &Connection, book: &Book, view: &View) -> Result<Received> {
    let mut received = Received::default();
    for (kind, id) in differing(book, view) {
        match kind {
            Kind::Task => received.tasks.push(number(id)?),
            Kind::Board => received.boards.push(number(id)?),
            Kind::Period => {
                received.period_notes.push(period(c, id, view)?);
            }
        }
    }
    received.tasks.sort_unstable();
    received.boards.sort_unstable();
    // Release unique names and occurrences first, so that two rows can swap.
    for id in &received.boards {
        c.execute("UPDATE projects SET name=NULL WHERE id=?1", [id])?;
    }
    for id in &received.tasks {
        c.execute("UPDATE placements SET previous=NULL WHERE item=?1", [id])?;
        if view.tasks.get(id).is_none_or(Option::is_none) {
            c.execute("DELETE FROM placements WHERE item=?1", [id])?;
            c.execute("DELETE FROM todos WHERE id=?1", [id])?;
            c.execute("DELETE FROM deleted_links WHERE owner=?1", [id])?;
        }
    }
    for id in &received.boards {
        board(c, *id, view)?;
    }
    for id in &received.tasks {
        task(c, *id, view)?;
    }
    received.reordered = reorder(c, view)?;
    Ok(received)
}

/// Entities whose displayed fields differ from this planner.
fn differing<'a>(book: &'a Book, view: &View) -> Vec<&'a Entity> {
    let differs = |((kind, id), record): &(&Entity, &Record)| {
        let shown_gone = record
            .get("gone")
            .is_some_and(|r| r.shown == Some(true.into()));
        match view.entity(*kind, id) {
            None => !shown_gone && record.values().any(|r| r.shown.is_some()),
            Some(fields) => {
                shown_gone
                    || fields.iter().any(|(field, value)| {
                        field != "order"
                            && record.get(field).and_then(|r| r.shown.as_ref()) != Some(value)
                    })
            }
        }
    };
    let entities = book.entities.iter().filter(differs);
    entities.map(|(entity, _)| entity).collect()
}

/// Whether showing this planner would change any row. Local moves are already
/// in place, so the order never differs by itself.
pub(super) fn differs(book: &Book, view: &View) -> Result<bool> {
    Ok(!differing(book, view).is_empty())
}

fn number(id: &str) -> Result<i64> {
    id.parse().map_err(|_| Error::Invalid("identifier".into()))
}

fn period(c: &Connection, id: &str, view: &View) -> Result<Placement> {
    let invalid = || Error::Invalid("period".into());
    let (lane, start) = id.split_once('/').ok_or_else(invalid)?;
    let horizon = match lane {
        "1" => Horizon::Week,
        "2" => Horizon::Month,
        _ => return Err(invalid()),
    };
    let place = Placement::new(horizon, start.parse::<NaiveDate>().map_err(|_| invalid())?);
    if place != place.period_start() {
        return Err(invalid());
    }
    let note: String = view
        .periods
        .get(id)
        .map_or(Ok(String::new()), |f| get(f, "note"))?;
    if note.is_empty() {
        c.execute(
            "DELETE FROM period_notes WHERE lane=?1 AND start=?2",
            (horizon as usize, start),
        )?;
    } else {
        c.execute(
            "INSERT OR REPLACE INTO period_notes(lane,start,note) VALUES(?1,?2,?3)",
            (horizon as usize, start, note),
        )?;
    }
    Ok(place)
}

fn board(c: &Connection, id: i64, view: &View) -> Result<()> {
    let Some(Some(fields)) = view.boards.get(&id) else {
        c.execute("DELETE FROM projects WHERE id=?1", [id])?;
        return Ok(());
    };
    c.execute(
        "INSERT INTO projects(id,name,style,favourite,archived) VALUES(?1,?2,?3,?4,?5)
         ON CONFLICT(id) DO UPDATE SET name=excluded.name,style=excluded.style,
            favourite=excluded.favourite,archived=excluded.archived",
        params![
            id,
            get::<Option<String>>(fields, "name")?,
            get::<usize>(fields, "style")?,
            get::<bool>(fields, "favourite")?,
            get::<bool>(fields, "archived")?,
        ],
    )?;
    c.execute("DELETE FROM board_columns WHERE project=?1", [id])?;
    for (position, column) in get::<Vec<i64>>(fields, "column_order")?.iter().enumerate() {
        c.execute(
            "INSERT INTO board_columns(project,col,position,name,color,collapsed)
             VALUES(?1,?2,?3,?4,?5,?6)",
            params![
                id,
                column,
                position,
                get::<String>(fields, &format!("col.{column}.name"))?,
                get::<Option<usize>>(fields, &format!("col.{column}.color"))?.unwrap_or(0),
                get::<Option<bool>>(fields, &format!("col.{column}.collapsed"))?.unwrap_or(false),
            ],
        )?;
    }
    c.execute("DELETE FROM template_steps WHERE project=?1", [id])?;
    let steps: Vec<(String, i64, Option<usize>, i64)> = get(fields, "steps")?;
    for (position, (title, lane, parent, column)) in steps.iter().enumerate() {
        c.execute(
            "INSERT INTO template_steps(project,position,title,lane,parent,board_column)
             VALUES(?1,?2,?3,?4,?5,?6)",
            params![id, position, title, lane, parent, column],
        )?;
    }
    Ok(())
}

fn task(c: &Connection, id: i64, view: &View) -> Result<()> {
    let Some(Some(fields)) = view.tasks.get(&id) else {
        return Ok(());
    };
    let when: When = get(fields, "when")?;
    let (done, day): (bool, Option<String>) = get(fields, "done")?;
    let board: Option<(i64, Option<i64>)> = get(fields, "board")?;
    c.prepare_cached(
        "INSERT INTO todos(id,title,completed) VALUES(?1,?2,?3)
         ON CONFLICT(id) DO UPDATE SET title=excluded.title,completed=excluded.completed",
    )?
    .execute(params![id, get::<String>(fields, "title")?, done])?;
    c.prepare_cached(
        "INSERT INTO placements(item,lane,period,cadence,anchor,starts,ends,parent,project,
            board_column,removed,deadline,notes,tags,previous)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)
         ON CONFLICT(item) DO UPDATE SET lane=excluded.lane,period=excluded.period,
            cadence=excluded.cadence,anchor=excluded.anchor,starts=excluded.starts,
            ends=excluded.ends,parent=excluded.parent,project=excluded.project,
            board_column=excluded.board_column,removed=excluded.removed,
            deadline=excluded.deadline,notes=excluded.notes,tags=excluded.tags,
            previous=excluded.previous",
    )?
    .execute(params![
        id,
        when.lane,
        when.period,
        when.cadence,
        when.anchor,
        when.starts,
        when.ends,
        get::<Option<i64>>(fields, "parent")?,
        board.map(|b| b.0),
        board.and_then(|b| b.1),
        get::<bool>(fields, "removed")?,
        get::<Option<String>>(fields, "deadline")?,
        get::<String>(fields, "notes")?,
        get::<String>(fields, "tags")?,
        get::<Option<i64>>(fields, "previous")?,
    ])?;
    if when.extra_days > 0 {
        c.execute(
            "INSERT INTO task_spans VALUES(?1,?2) ON CONFLICT DO UPDATE SET extra_days=excluded.extra_days",
            (id, when.extra_days),
        )?;
    } else {
        c.execute("DELETE FROM task_spans WHERE task=?1", [id])?;
    }
    if let Some(day) = day {
        c.execute(
            "INSERT INTO completion_days VALUES(?1,?2) ON CONFLICT DO UPDATE SET day=excluded.day",
            (id, day),
        )?;
    } else {
        c.execute("DELETE FROM completion_days WHERE task=?1", [id])?;
    }
    if get::<bool>(fields, "priority")? {
        c.execute("INSERT OR IGNORE INTO priorities VALUES(?1)", [id])?;
    } else {
        c.execute("DELETE FROM priorities WHERE item=?1", [id])?;
    }
    c.execute("DELETE FROM deleted_links WHERE owner=?1", [id])?;
    for child in get::<Vec<i64>>(fields, "links")? {
        c.execute("INSERT INTO deleted_links VALUES(?1,?2)", (id, child))?;
    }
    Ok(())
}

fn reorder(c: &Connection, view: &View) -> Result<bool> {
    let current: HashMap<i64, i64> = c
        .prepare("SELECT item,sort_order FROM placements JOIN todos ON item=id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    // A task inserted just now has the column default, which means nothing.
    let order: Vec<_> = view
        .order
        .iter()
        .map(|id| (*id, current.get(id).copied().filter(|n| *n > 0)))
        .collect();
    let moved = order::renumber(&order);
    let mut update = c.prepare("UPDATE todos SET sort_order=?2 WHERE id=?1")?;
    for (id, number) in &moved {
        update.execute((id, number))?;
    }
    Ok(!moved.is_empty())
}
