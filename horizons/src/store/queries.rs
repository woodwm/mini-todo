use crate::domain::{Column, Horizon, Item, Project, Repeat, Schedule, Step};
use mini_todo_core::Database;
use rusqlite::{Connection, Result};

pub(super) fn read(c: &Connection) -> Result<Vec<Item>> {
    read_items(c, None)
}

pub(super) fn read_items(c: &Connection, only: Option<i64>) -> Result<Vec<Item>> {
    // Keep both sides of the progress join indexed for single-task edits.
    let (children, tasks) = if only.is_some() {
        ("parent=?1", "AND item=?1")
    } else {
        ("parent IS NOT NULL", "")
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
    let mut statement = c.prepare(&format!(
        "WITH progress AS (
            SELECT parent AS owner, sum(completed) AS done, count(*) AS total
            FROM placements JOIN todos ON item=id WHERE {children} AND removed=0 GROUP BY parent
        )
        SELECT id,title,lane,completed,period,parent,coalesce(done,0),coalesce(total,0),project,cadence,anchor,starts,ends,board_column,deadline,placements.notes,placements.tags,EXISTS(SELECT 1 FROM priorities WHERE priorities.item=todos.id),{completion}
        FROM todos JOIN placements ON item=id LEFT JOIN progress ON owner=id WHERE removed=0 {tasks}
        ORDER BY sort_order,id",
    ))?;
    statement
        .query_map(rusqlite::params_from_iter(only), |r| {
            Ok(Item {
                priority: r.get(17)?,
                completed_on: r
                    .get::<_, Option<String>>(18)?
                    .map(|d| d.parse().map_err(|_| rusqlite::Error::InvalidQuery))
                    .transpose()?,
                notes: r.get(15)?,
                tags: r.get(16)?,
                id: r.get(0)?,
                title: r.get(1)?,
                lane: Horizon::ALL[r.get::<_, usize>(2)?],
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
                    repeat: Repeat::ALL[r.get::<_, usize>(9)?],
                    anchor: r.get(10)?,
                    block: r.get::<_, Option<u16>>(11)?.zip(r.get(12)?),
                },
                progress: (r.get(6)?, r.get(7)?),
            })
        })?
        .collect()
}

pub fn load(db: &Database) -> Result<Vec<Item>> {
    db.with_connection(read)
}

pub(super) fn projects(c: &Connection) -> Result<Vec<Project>> {
    let mut layouts = std::collections::HashMap::<i64, Vec<Column>>::new();
    let mut cols = c.prepare(
        "SELECT project,col,name,color,collapsed FROM board_columns ORDER BY project,position",
    )?;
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
    let mut query = c.prepare(
        "SELECT s.project,s.title,s.lane,s.parent,s.board_column FROM template_steps s
        JOIN projects p ON p.id=s.project WHERE p.name IS NOT NULL ORDER BY s.project,s.position",
    )?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        templates.entry(row.get(0)?).or_default().push(Step {
            title: row.get(1)?,
            lane: Horizon::ALL[row.get::<_, usize>(2)?],
            parent: row.get(3)?,
            column: row.get(4)?,
        });
    }
    c.prepare("SELECT id,name,style,favourite,archived FROM projects WHERE name IS NOT NULL ORDER BY archived,favourite DESC,name")?
        .query_map([], |r| {
            let id=r.get(0)?;
            Ok(Project {
                id,
                name: r.get(1)?,
                style: r.get(2)?,columns:layouts.remove(&id).ok_or(rusqlite::Error::InvalidQuery)?,
                favourite: r.get(3)?,
                archived: r.get(4)?,
                template:templates.remove(&id),
            })
        })?
        .collect()
}
pub fn load_projects(db: &Database) -> Result<Vec<Project>> {
    db.with_connection(projects)
}
