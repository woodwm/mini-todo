use crate::domain::{Column, Horizon, Item, Placement, Project, Repeat, Schedule, Step};
use mini_todo_core::Database;
use rusqlite::{Connection, Result};
use std::collections::HashMap;

pub fn load_period_notes(db: &Database) -> Result<HashMap<Placement, String>> {
    db.with_connection(period_notes)
}

pub(super) fn period_notes(c: &Connection) -> Result<HashMap<Placement, String>> {
    if !c
        .prepare("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='period_notes'")?
        .exists([])?
    {
        return Ok(HashMap::new());
    }
    let mut stmt = c.prepare("SELECT lane,start,note FROM period_notes")?;
    stmt.query_map([], |row| {
        let lane = match row.get::<_, usize>(0)? {
            1 => Horizon::Week,
            2 => Horizon::Month,
            _ => return Err(rusqlite::Error::InvalidQuery),
        };
        let date = row
            .get::<_, String>(1)?
            .parse()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        let place = Placement::new(lane, date);
        if place != place.period_start() {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok((place, row.get(2)?))
    })?
    .collect()
}

fn has_spans(c: &Connection) -> Result<bool> {
    c.prepare("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='task_spans'")?
        .exists([])
}

pub(crate) fn read(c: &Connection) -> Result<Vec<Item>> {
    read_items(c, None)
}

pub(crate) fn read_items(c: &Connection, only: Option<i64>) -> Result<Vec<Item>> {
    query_items(c, only, true)
}

/// Load tasks and projects from the same SQLite snapshot without reserving
/// the writer. Unrequested note bodies never enter the result set.
pub fn read_snapshot(db: &Database, include_notes: bool) -> Result<(Vec<Item>, Vec<Project>)> {
    db.with_connection(|c| {
        let tx = c.unchecked_transaction()?;
        let items = query_items(&tx, None, include_notes)?;
        let boards = projects(&tx)?;
        tx.commit()?;
        Ok((items, boards))
    })
}

pub(crate) fn query_items(
    c: &Connection,
    only: Option<i64>,
    include_notes: bool,
) -> Result<Vec<Item>> {
    select_items(
        c,
        only.map_or(Selection::All, Selection::One),
        if include_notes {
            "placements.notes"
        } else {
            "''"
        },
    )
}

/// Only an existing details target needs its old note for translation and
/// undo. Newly created rows come from the ordered command refresh instead.
pub(crate) fn mutation_items(c: &Connection, targets: &[i64]) -> Result<Vec<Item>> {
    if targets.is_empty() {
        return query_items(c, None, false);
    }
    // At most 100 typed integer keys after mutation authorization.
    let ids = targets
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    select_items(
        c,
        Selection::All,
        &format!("CASE WHEN item IN ({ids}) THEN placements.notes ELSE '' END"),
    )
}

enum Selection {
    All,
    One(i64),
    Family(i64),
}

/// The policy projection needs the direct parent and children, including links
/// across boards. It recomputes progress after removing invisible children.
pub(crate) fn task_snapshot(
    c: &Connection,
    id: i64,
    notes: bool,
) -> Result<(Vec<Item>, Vec<Project>)> {
    let body = if notes {
        "CASE WHEN item=?1 THEN placements.notes ELSE '' END"
    } else {
        "''"
    };
    let items = select_items(c, Selection::Family(id), body)?;
    let mut ids: Vec<_> = items.iter().filter_map(|i| i.project).collect();
    ids.sort_unstable();
    ids.dedup();
    let boards = if ids.is_empty() {
        Vec::new()
    } else {
        read_projects(c, Some(&ids))?
    };
    Ok((items, boards))
}

#[cfg(test)]
thread_local! {
    pub(crate) static DECODED: std::cell::Cell<(usize,usize)> = const { std::cell::Cell::new((0,0)) };
}

fn select_items(c: &Connection, selection: Selection, notes: &str) -> Result<Vec<Item>> {
    let (only, children, tasks) = match selection {
        Selection::All => (None, "parent IS NOT NULL", ""),
        Selection::One(id) => (Some(id), "parent=?1", "AND item=?1"),
        Selection::Family(id) => (
            Some(id),
            "0",
            "AND item IN (
            SELECT ?1 UNION ALL SELECT parent FROM placements WHERE item=?1
            UNION ALL SELECT item FROM placements WHERE parent=?1)",
        ),
    };
    // Snapshots created before completion tracking have no dates to report.
    let completion = if c
        .prepare("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='completion_days'")?
        .exists([])?
    {
        "(SELECT day FROM completion_days WHERE task=todos.id)"
    } else {
        "NULL"
    };
    // Backups predating multi-day schedules have no spans table.
    let span = if has_spans(c)? {
        "coalesce((SELECT extra_days FROM task_spans WHERE task=todos.id),0)"
    } else {
        "0"
    };
    let mut statement = c.prepare(&format!(
        "WITH progress AS (
            SELECT parent AS owner, sum(completed) AS done, count(*) AS total
            FROM placements JOIN todos ON item=id WHERE {children} AND removed=0 GROUP BY parent
        )
        SELECT id,title,lane,completed,period,parent,coalesce(done,0),coalesce(total,0),project,cadence,anchor,starts,ends,board_column,deadline,{notes},placements.tags,EXISTS(SELECT 1 FROM priorities WHERE priorities.item=todos.id),{completion},{span}
        FROM todos JOIN placements ON item=id LEFT JOIN progress ON owner=id WHERE removed=0 {tasks}
        ORDER BY sort_order,id",
    ))?;
    statement
        .query_map(rusqlite::params_from_iter(only), |r| {
            let item = Item {
                priority: r.get(17)?,
                completed_on: r
                    .get::<_, Option<String>>(18)?
                    .map(|d| d.parse().map_err(|_| rusqlite::Error::InvalidQuery))
                    .transpose()?,
                notes: r.get(15)?,
                tags: r.get(16)?,
                id: r.get(0)?,
                title: r.get(1)?,
                lane: *Horizon::ALL
                    .get(r.get::<_, usize>(2)?)
                    .ok_or(rusqlite::Error::InvalidQuery)?,
                done: r.get(3)?,
                period: r
                    .get::<_, Option<String>>(4)?
                    .map(|value| {
                        value.parse().map_err(|err| {
                            rusqlite::Error::FromSqlConversionFailure(
                                4,
                                rusqlite::types::Type::Text,
                                Box::new(err),
                            )
                        })
                    })
                    .transpose()?,
                parent: r.get(5)?,
                project: r.get(8)?,
                column: r.get(13)?,
                deadline: r
                    .get::<_, Option<String>>(14)?
                    .map(|d| d.parse().map_err(|_| rusqlite::Error::InvalidQuery))
                    .transpose()?,
                schedule: Schedule {
                    extra_days: r.get(19)?,
                    repeat: *Repeat::ALL
                        .get(r.get::<_, usize>(9)?)
                        .ok_or(rusqlite::Error::InvalidQuery)?,
                    anchor: r.get(10)?,
                    block: r.get::<_, Option<u16>>(11)?.zip(r.get(12)?),
                },
                progress: (r.get(6)?, r.get(7)?),
            };
            if item.schedule.extra_days > 0
                && (item.lane != Horizon::Today
                    || !item.period.is_some_and(|d| item.schedule.valid_span(d)))
            {
                return Err(rusqlite::Error::InvalidQuery);
            }
            #[cfg(test)]
            DECODED.with(|counts| {
                let (rows, bytes) = counts.get();
                counts.set((rows + 1, bytes + item.notes.len()));
            });
            Ok(item)
        })?
        .collect()
}

pub fn load(db: &Database) -> Result<Vec<Item>> {
    db.with_connection(read)
}

pub(crate) fn projects(c: &Connection) -> Result<Vec<Project>> {
    read_projects(c, None)
}

pub(crate) fn project(c: &Connection, id: i64) -> Result<Project> {
    read_projects(c, Some(&[id]))?
        .pop()
        .ok_or(rusqlite::Error::QueryReturnedNoRows)
}

fn read_projects(c: &Connection, ids: Option<&[i64]>) -> Result<Vec<Project>> {
    // Only integer database keys are interpolated. Avoid a host parameter
    // limit for a parent whose children span many different boards.
    let restrict = |column: &str| match ids {
        None => String::new(),
        Some(ids) => format!(
            " AND {column} IN ({})",
            ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
        ),
    };
    let mut layouts = std::collections::HashMap::<i64, Vec<Column>>::new();
    let mut cols = c.prepare(&format!(
        "SELECT project,col,name,color,collapsed FROM board_columns
         WHERE 1 {} ORDER BY project,position",
        restrict("project"),
    ))?;
    let mut rows = cols.query([])?;
    while let Some(row) = rows.next()? {
        layouts.entry(row.get(0)?).or_default().push(Column {
            id: row.get(1)?,
            name: row.get(2)?,
            color: row.get(3)?,
            collapsed: row.get(4)?,
        });
    }
    let mut templates = std::collections::HashMap::<i64, Vec<Step>>::new();
    let mut query = c.prepare(&format!(
        "SELECT s.project,s.title,s.lane,s.parent,s.board_column FROM template_steps s
         JOIN projects p ON p.id=s.project WHERE p.name IS NOT NULL {}
         ORDER BY s.project,s.position",
        restrict("s.project"),
    ))?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        templates.entry(row.get(0)?).or_default().push(Step {
            title: row.get(1)?,
            lane: *Horizon::ALL
                .get(row.get::<_, usize>(2)?)
                .ok_or(rusqlite::Error::InvalidQuery)?,
            parent: row.get(3)?,
            column: row.get(4)?,
        });
    }
    c.prepare(&format!(
        "SELECT id,name,style,favourite,archived FROM projects WHERE name IS NOT NULL {}
         ORDER BY archived,favourite DESC,name,id",
        restrict("id"),
    ))?
    .query_map([], |r| {
        let id = r.get(0)?;
        Ok(Project {
            id,
            name: r.get(1)?,
            style: r.get(2)?,
            columns: layouts.remove(&id).ok_or(rusqlite::Error::InvalidQuery)?,
            favourite: r.get(3)?,
            archived: r.get(4)?,
            template: templates.remove(&id),
        })
    })?
    .collect()
}
pub fn load_projects(db: &Database) -> Result<Vec<Project>> {
    db.with_connection(projects)
}
