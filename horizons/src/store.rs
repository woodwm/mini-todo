#[path = "recovery.rs"]
pub mod recovery;
use chrono::{Datelike, Days, NaiveDate};
use mini_todo_core::{Database, ids};
use rusqlite::{Connection, OptionalExtension, Result};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum Horizon {
    Today,
    Week,
    Month,
    Year,
    Lifetime,
    Inbox,
}

impl Horizon {
    pub const BOARD: [Self; 5] = [
        Self::Today,
        Self::Week,
        Self::Month,
        Self::Year,
        Self::Lifetime,
    ];

    pub const ALL: [Self; 6] = [
        Self::Today,
        Self::Week,
        Self::Month,
        Self::Year,
        Self::Lifetime,
        Self::Inbox,
    ];

    pub fn undated(self) -> bool {
        matches!(self, Self::Lifetime | Self::Inbox)
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Week => "This week",
            Self::Month => "This month",
            Self::Year => "This year",
            Self::Lifetime => "Lifetime",
            Self::Inbox => "Inbox",
        }
    }

    pub fn start(self, date: NaiveDate) -> Option<NaiveDate> {
        match self {
            Self::Today => Some(date),
            Self::Week => {
                date.checked_sub_days(Days::new(date.weekday().num_days_from_monday().into()))
            }
            Self::Month => date.with_day(1),
            Self::Year => date.with_ordinal(1),
            Self::Lifetime | Self::Inbox => None,
        }
    }

    pub fn subtitle(self, date: NaiveDate) -> String {
        match self {
            Self::Today => date.format("%a, %-d %b").to_string(),
            Self::Week => {
                let monday = self.start(date).unwrap();
                format!(
                    "{} – {}",
                    monday.format("%-d %b"),
                    (monday + Days::new(6)).format("%-d %b")
                )
            }
            Self::Month => date.format("%B %Y").to_string(),
            Self::Year => date.year().to_string(),
            Self::Lifetime => "Anytime".into(),
            Self::Inbox => "Inbox".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(usize)]
pub enum Repeat {
    #[default]
    Off,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl Repeat {
    pub const ALL: [Self; 5] = [
        Self::Off,
        Self::Daily,
        Self::Weekly,
        Self::Monthly,
        Self::Yearly,
    ];
    pub fn label(self) -> &'static str {
        ["Off", "Daily", "Weekly", "Monthly", "Yearly"][self as usize]
    }
    fn next(self, date: NaiveDate, anchor: u32) -> Option<NaiveDate> {
        let next = match self {
            Self::Off => return None,
            Self::Daily => date.succ_opt()?,
            Self::Weekly => date.checked_add_days(Days::new(7))?,
            Self::Monthly | Self::Yearly => {
                let d = date.checked_add_months(chrono::Months::new(if self == Self::Monthly {
                    1
                } else {
                    12
                }))?;
                let last = d
                    .with_day(1)?
                    .checked_add_months(chrono::Months::new(1))?
                    .pred_opt()?
                    .day();
                d.with_day(anchor.min(last))?
            }
        };
        (next.year() <= 9999).then_some(next)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Schedule {
    pub block: Option<(u16, u16)>,
    pub repeat: Repeat,
    pub anchor: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct Column {
    pub id: i64,
    pub name: String,
    pub color: usize,
    pub collapsed: bool,
}

pub fn workflow(style: usize) -> Vec<Column> {
    let names: &[&str] = match style {
        1 => &["Ideas", "Experiments", "Writing", "Review", "Published"],
        2 => &["Backlog", "In progress", "Review", "Done"],
        3 => &["Resources", "Studying", "Practising", "Mastered"],
        4 => &["Someday", "Next", "Doing", "Done"],
        5 => &["Wishlist", "Planning", "Booked", "Ready"],
        _ => &["To do"],
    };
    names
        .iter()
        .enumerate()
        .map(|(i, name)| Column {
            id: i as i64,
            name: name.to_string(),
            color: if i + 1 == names.len() && i > 0 { 4 } else { i },
            collapsed: false,
        })
        .collect()
}

#[derive(Clone, Debug)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub style: usize,
    pub columns: Vec<Column>,
    pub favourite: bool,
    pub archived: bool,
    pub template: Option<Vec<Step>>,
}

#[derive(Clone, Debug)]
pub struct Step {
    pub title: String,
    pub lane: Horizon,
    pub parent: Option<usize>,
    pub column: i64,
}

#[derive(Debug)]
pub struct Item {
    pub priority: bool,
    pub notes: String,
    pub tags: String,
    pub id: i64,
    pub title: String,
    pub lane: Horizon,
    pub done: bool,
    pub completed_on: Option<NaiveDate>,
    pub period: Option<NaiveDate>,
    pub parent: Option<i64>,
    pub progress: (usize, usize),
    pub schedule: Schedule,
    pub project: Option<i64>,
    pub column: Option<i64>,
    pub deadline: Option<NaiveDate>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub lane: Horizon,
    pub date: NaiveDate,
}

impl Placement {
    pub fn new(lane: Horizon, date: NaiveDate) -> Self {
        Self { lane, date }
    }
    pub fn matches(self, item: &Item) -> bool {
        self.lane == item.lane && self.lane.start(self.date) == item.period
    }
}

impl Item {
    // Moving a recurring task to a different day starts a new monthly anchor.
    // Undo uses the previous schedule verbatim, including its original anchor.
    pub fn edit(&self, title: String, place: Placement, mut schedule: Schedule) -> Change {
        schedule.anchor =
            if self.period == Some(place.date) && self.schedule.repeat == schedule.repeat {
                self.schedule.anchor
            } else {
                None
            };
        Change::Edit(self.id, title, place, schedule)
    }

    pub fn move_to(&self, place: Placement) -> Change {
        self.edit(self.title.clone(), place, self.schedule)
    }

    pub fn placement(&self, fallback: NaiveDate) -> Placement {
        Placement::new(self.lane, self.period.unwrap_or(fallback))
    }
}

#[derive(Clone)]
pub enum Change {
    Batch(Vec<Change>),
    Priority(i64, bool),
    Order(Vec<i64>),
    Email(
        crate::email::Email,
        Placement,
        Schedule,
        Option<(i64, Option<i64>)>,
    ),
    Create {
        title: String,
        place: Placement,
        parent: Option<i64>,
        schedule: Schedule,
        project: Option<(i64, Option<i64>)>,
    },
    Complete(i64, bool),
    RestoreCompletion(i64, Option<NaiveDate>),
    Details(i64, String, String, String),
    Edit(i64, String, Placement, Schedule),
    RemoveCreated(i64),
    Delete(i64),
    Restore(i64, Vec<i64>),
    Link(i64, Option<i64>),
    Assign(i64, Option<(i64, Option<i64>)>),
    Layout(i64, Vec<Column>, Vec<(i64, i64)>),
    Deadline(i64, Option<NaiveDate>),
    Project(i64, Option<String>),
    Start(Project, Vec<Step>, NaiveDate),
    UndoStart(i64, Vec<i64>),
    Organise(i64, bool, bool),
    UndoOccurrence(i64, i64),
}

pub fn profile(base: &Path, demo: bool) -> PathBuf {
    base.join("Horizons")
        .join(if demo { "Demo" } else { "Personal" })
}

pub fn open(dir: &Path, demo: bool, date: NaiveDate) -> std::result::Result<Database, String> {
    let db = Database::open(&dir.join("data.db"))?;
    db.with_transaction(|tx| -> Result<()> {
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS horizons_migrations(version INTEGER PRIMARY KEY)",
        )?;
        let version: i64 = tx.query_row(
            "SELECT coalesce(max(version),0) FROM horizons_migrations",
            [],
            |r| r.get(0),
        )?;
        if version == 0 {
            tx.execute_batch(
                "CREATE TABLE placements (
                item INTEGER PRIMARY KEY REFERENCES todos(id) ON DELETE CASCADE,
                lane INTEGER NOT NULL CHECK(lane BETWEEN 0 AND 4),
                period TEXT, parent INTEGER REFERENCES todos(id) ON DELETE SET NULL,
                CHECK ((lane=4) = (period IS NULL))
            );
            INSERT INTO horizons_migrations VALUES (1);",
            )?;
            if demo {
                seed(tx, date)?;
            }
        }
        if version<2 {
            // Preserve the five original lane numbers. Inbox is a separate undated lane.
            tx.execute_batch("CREATE TABLE placements_v2 (
                item INTEGER PRIMARY KEY REFERENCES todos(id) ON DELETE CASCADE,
                lane INTEGER NOT NULL CHECK(lane BETWEEN 0 AND 5),
                period TEXT, parent INTEGER REFERENCES todos(id) ON DELETE SET NULL,
                CHECK ((lane IN (4,5)) = (period IS NULL))
            );
            INSERT INTO placements_v2(item,lane,period,parent) SELECT item,lane,period,parent FROM placements;
            DROP TABLE placements;
            ALTER TABLE placements_v2 RENAME TO placements;
            INSERT INTO horizons_migrations VALUES (2);")?;
        }
        if version<3{
            tx.execute_batch("CREATE TABLE projects(id INTEGER PRIMARY KEY, name TEXT COLLATE NOCASE UNIQUE);
                ALTER TABLE placements ADD COLUMN project INTEGER REFERENCES projects(id);
                ALTER TABLE placements ADD COLUMN removed INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE placements ADD COLUMN cadence INTEGER NOT NULL DEFAULT 0 CHECK(cadence BETWEEN 0 AND 4);
                ALTER TABLE placements ADD COLUMN anchor INTEGER;
                ALTER TABLE placements ADD COLUMN starts INTEGER;
                ALTER TABLE placements ADD COLUMN ends INTEGER;
                ALTER TABLE placements ADD COLUMN previous INTEGER REFERENCES todos(id) ON DELETE SET NULL;
                CREATE UNIQUE INDEX occurrence ON placements(previous);
                CREATE INDEX placement_parent ON placements(parent);
                INSERT INTO horizons_migrations VALUES (3);")?;
        }
        if version < 4 {
            tx.execute_batch("ALTER TABLE projects ADD COLUMN style INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE projects ADD COLUMN favourite INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE projects ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;
                CREATE TABLE template_steps(
                    project INTEGER REFERENCES projects(id) ON DELETE CASCADE,
                    position INTEGER, title TEXT NOT NULL, lane INTEGER CHECK(lane BETWEEN 0 AND 5),
                    parent INTEGER, PRIMARY KEY(project,position));
                INSERT INTO horizons_migrations VALUES (4);")?;
        }
        if version<5 {
            tx.execute_batch("CREATE TABLE board_columns(
                project INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                col INTEGER NOT NULL, position INTEGER NOT NULL, name TEXT NOT NULL,
                color INTEGER NOT NULL, collapsed INTEGER NOT NULL, PRIMARY KEY(project,col));
                ALTER TABLE placements ADD COLUMN board_column INTEGER;
                ALTER TABLE placements ADD COLUMN deadline TEXT;
                ALTER TABLE template_steps ADD COLUMN board_column INTEGER NOT NULL DEFAULT 0;
                UPDATE placements SET board_column=0 WHERE project IS NOT NULL;
                INSERT INTO horizons_migrations VALUES(5);")?;
            let boards=tx.prepare("SELECT id,style FROM projects")?.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,usize>(1)?)))?.collect::<Result<Vec<_>>>()?;
            for (id,style) in boards{write_columns(tx,id,&workflow(style))?;}
        }
        if version < 6 {
            tx.execute_batch("ALTER TABLE placements ADD COLUMN notes TEXT NOT NULL DEFAULT '';
                ALTER TABLE placements ADD COLUMN tags TEXT NOT NULL DEFAULT '';
                INSERT INTO horizons_migrations VALUES(6);")?;
        }
        if version == 7 {
            // Keep personal edits and import any distinct message into the same document.
            let legacy = tx.prepare("SELECT item,notes,email_html FROM placements WHERE email_html IS NOT NULL")?
                .query_map([], |r| Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?
                .collect::<Result<Vec<_>>>()?;
            for (id, notes, html) in legacy {
                let markdown = crate::reader::migrate(&notes, &html);
                tx.execute("UPDATE placements SET notes=?1 WHERE item=?2", (markdown,id))?;
            }
            tx.execute_batch("ALTER TABLE placements DROP COLUMN email_html;")?;
        }
        tx.execute_batch("CREATE TABLE IF NOT EXISTS priorities(item INTEGER PRIMARY KEY REFERENCES todos(id) ON DELETE CASCADE);")?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS horizons_preferences(name TEXT PRIMARY KEY,value TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS deleted_links(owner INTEGER, child INTEGER, PRIMARY KEY(owner,child));")?;
        if version < 8 {
            tx.execute_batch("INSERT INTO horizons_migrations VALUES (8);")?;
        }
        Ok(())
    })
    .map_err(|e| e.to_string())?;
    Ok(db)
}

fn insert(
    c: &Connection,
    title: &str,
    lane: Horizon,
    parent: Option<i64>,
    day: NaiveDate,
) -> Result<i64> {
    let id = ids::insert_with_fresh_id(ids::new_id, |id| {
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

fn seed(c: &Connection, day: NaiveDate) -> Result<()> {
    use Horizon::*;
    let add = |title, lane, parent| insert(c, title, lane, parent, day);
    let career = add("Become a professor", Lifetime, None)?;
    add("Write a book", Lifetime, None)?;
    add("Walk the Camino", Lifetime, None)?;
    let papers = add("Publish three papers", Year, Some(career))?;
    let race = add("Run a marathon", Year, None)?;
    let japan = add("Explore Japan", Year, None)?;
    let manuscript = add("Submit manuscript", Month, Some(papers))?;
    let distance = add("Run 80 km", Month, Some(race))?;
    let kyoto = add("Plan Kyoto trip", Month, Some(japan))?;
    let intro = add("Write introduction", Week, Some(manuscript))?;
    add("Draft proposal", Week, None)?;
    let run = add("Run 20 km", Week, Some(distance))?;
    let tickets = add("Book train tickets", Week, Some(kyoto))?;
    add("Read two papers", Today, Some(intro))?;
    add("Run 5 km", Today, Some(run))?;
    add("Call Mum", Today, None)?;
    let refs = add("Collect references", Today, Some(intro))?;
    c.execute(
        "UPDATE todos SET completed=1 WHERE id IN (?1,?2)",
        (tickets, refs),
    )?;
    Ok(())
}

fn read(c: &Connection) -> Result<Vec<Item>> {
    read_items(c, None)
}

fn read_items(c: &Connection, only: Option<i64>) -> Result<Vec<Item>> {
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

fn write_columns(c: &Connection, project: i64, columns: &[Column]) -> Result<()> {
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

fn assign(c: &Connection, item: i64, target: Option<(i64, Option<i64>)>) -> Result<()> {
    let (project, col) = if let Some((board, target)) = target {
        let col=c.query_row("SELECT col FROM board_columns WHERE project=?1 AND (?2 IS NULL OR col=?2) ORDER BY position LIMIT 1",(board,target),|r|r.get::<_,i64>(0))?;
        (Some(board), Some(col))
    } else {
        (None, None)
    };
    c.execute(
        "UPDATE placements SET project=?1,board_column=?2 WHERE item=?3",
        (project, col, item),
    )?;
    Ok(())
}

fn projects(c: &Connection) -> Result<Vec<Project>> {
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
    db.with_transaction(|tx| save_details(tx, id, title, notes, tags))
}

fn set_schedule(c: &Connection, id: i64, lane: Horizon, schedule: Schedule) -> Result<()> {
    let s = if lane == Horizon::Today {
        schedule
    } else {
        Schedule::default()
    };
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

fn complete(tx: &Connection, id: i64, done: bool) -> Result<Option<i64>> {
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
        "INSERT OR REPLACE INTO completion_days SELECT id,date(updated_at) FROM todos WHERE id=?1",
        [id],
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
    let child = insert(tx, &title, Horizon::Today, parent, date)?;
    tx.execute("UPDATE placements SET (project,board_column,cadence,starts,ends,notes,tags)=(SELECT project,board_column,cadence,starts,ends,notes,tags FROM placements WHERE item=?1),anchor=?2,previous=?1 WHERE item=?3",(id,anchor,child))?;
    Ok(Some(child))
}

pub struct Saved {
    incremental: bool,
    pub occurrences: std::collections::HashMap<i64, i64>,
    pub items: Vec<Item>,
    pub projects: Vec<Project>,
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

pub fn commit_for_board(db: &Database, change: Change) -> Result<Saved> {
    commit_inner(db, change, true)
}

// Keep the mutation, any next occurrence and the refreshed views in one transaction.
fn commit_inner(db: &Database, change: Change, incremental: bool) -> Result<Saved> {
    // Structural operations, deletes and batches still need the full view.
    let mut refresh = match &change {
        Change::Priority(id, _)
        | Change::Details(id, ..)
        | Change::Edit(id, ..)
        | Change::Deadline(id, _)
        | Change::Assign(id, _) => Some(vec![*id]),
        Change::Complete(id, _) | Change::RestoreCompletion(id, _) => Some(vec![*id]),
        Change::Create { parent, .. } => Some(parent.iter().copied().collect()),
        Change::Email(..) => Some(vec![]),
        _ => None,
    }
    .filter(|_| incremental);
    db.with_transaction(|tx|{
        if let Some(ids) = &mut refresh
            && let Change::Complete(id,_) | Change::RestoreCompletion(id,_) = &change
            && let Some(parent) = tx.query_row("SELECT parent FROM placements WHERE item=?1",[id],|r| r.get::<_,Option<i64>>(0))?
        {
            ids.push(parent);
        }
        let mut created=None;
        let mut started=None;
        let mut occurrences=std::collections::HashMap::new();
        let (changes,batch)=match change {
            Change::Batch(changes)=>(changes,true),
            one=>(vec![one],false),
        };
        for change in changes {
        match change {
            Change::Batch(_)=>return Err(rusqlite::Error::InvalidQuery),
            Change::Priority(id,flag)=>{
                if flag {tx.execute("INSERT OR IGNORE INTO priorities(item) VALUES (?1)",[id])?;}
                else {tx.execute("DELETE FROM priorities WHERE item=?1",[id])?;}
            }
            Change::Order(ids)=>{
                // Reuse just these positions, leaving unrelated tasks in their own slots.
                let mut read=tx.prepare("SELECT sort_order FROM todos WHERE id=?1")?;
                let mut positions=ids.iter().map(|id|read.query_row([id], |r|r.get::<_,i64>(0))).collect::<Result<Vec<_>>>()?;
                positions.sort_unstable();
                let mut update=tx.prepare("UPDATE todos SET sort_order=?1 WHERE id=?2")?;
                for (id,pos) in ids.into_iter().zip(positions){ update.execute((pos,id))?; }
            }
            Change::Email(email, place, schedule, project) => {
                let id = insert(tx, &email.title, place.lane, None, place.date)?;
                tx.execute("UPDATE placements SET notes=?1 WHERE item=?2", (email.notes, id))?;
                if schedule != Schedule::default() {
                    set_schedule(tx, id, place.lane, schedule)?;
                }
                assign(tx, id, project)?;
                created = Some(id);
            }
            Change::Create { title, place, parent, schedule, project } => {
                let id = insert(tx, &title, place.lane, parent, place.date)?;
                if schedule != Schedule::default() {
                    set_schedule(tx, id, place.lane, schedule)?;
                }
                assign(tx, id, project)?;
                created = Some(id);
            }
            Change::RemoveCreated(id)=>remove_created(tx,id)?,
            Change::UndoOccurrence(id,next)=>{
                remove_created(tx,next)?;
                complete(tx,id,false)?;
            }
            Change::Delete(id)=>{
                tx.execute("INSERT OR REPLACE INTO deleted_links SELECT parent,item FROM placements WHERE parent=?1 AND removed=0",[id])?;
                tx.execute("UPDATE placements SET parent=NULL WHERE parent=?1",[id])?;
                tx.execute("UPDATE placements SET removed=1 WHERE item=?1",[id])?;
            }
            Change::Restore(id,children)=>{
                tx.execute("UPDATE placements SET removed=0 WHERE item=?1",[id])?;
                if children.is_empty() {
                    let links=tx.prepare("SELECT child FROM deleted_links JOIN placements ON item=child WHERE owner=?1 AND parent IS NULL AND removed=0")?.query_map([id],|r|r.get::<_,i64>(0))?.collect::<Result<Vec<_>>>()?;
                    // The hierarchy may have changed while the task was in Trash.
                    for child in links {
                        if can_link(tx,child,id)? {
                            tx.execute("UPDATE placements SET parent=?1 WHERE item=?2",(id,child))?;
                        }
                    }
                } else {
                    for child in children {link(tx,child,Some(id))?;}
                }
                tx.execute("DELETE FROM deleted_links WHERE owner=?1",[id])?;
                tx.execute("UPDATE placements SET board_column=(SELECT col FROM board_columns WHERE project=placements.project ORDER BY position LIMIT 1) WHERE item=?1 AND project IS NOT NULL AND NOT EXISTS(SELECT 1 FROM board_columns WHERE project=placements.project AND col=placements.board_column)",[id])?;
            }
            Change::Link(id,parent)=>link(tx,id,parent)?,
            Change::Assign(id,target)=>assign(tx,id,target)?,
            Change::Deadline(id,date)=>{
                tx.execute("UPDATE placements SET deadline=?1 WHERE item=?2",(date.map(|d|d.to_string()),id))?;
            }
            Change::Layout(board,columns,restore)=>{
                write_columns(tx,board,&columns)?;
                // Deleted columns release their cards into the first remaining column.
                tx.execute("UPDATE placements SET board_column=?2 WHERE project=?1 AND removed=0 AND
                    NOT EXISTS(SELECT 1 FROM board_columns WHERE project=?1 AND col=placements.board_column)",(board,columns[0].id))?;
                for (item,col) in restore {assign(tx,item,Some((board,Some(col))))?;}
            }
            Change::Organise(id,favourite,archived)=>{
                tx.execute("UPDATE projects SET favourite=?2, archived=?3 WHERE id=?1",(id,favourite,archived))?;
            }
            Change::Start(board, steps, date)=>{
                tx.execute("INSERT INTO projects(id,name,style) VALUES (?1,?2,?3)",(board.id,board.name,board.style))?;
                write_columns(tx,board.id,&board.columns)?;
                let mut ids=Vec::new();
                if let Some(template)=board.template {
                    for (index,step) in template.iter().enumerate(){
                        tx.execute("INSERT INTO template_steps VALUES (?1,?2,?3,?4,?5,?6)",(board.id,index,&step.title,step.lane as usize,step.parent,step.column))?;
                    }
                } else {
                    // A user may have linked an older task to a newer parent.

                    for step in &steps {
                        let id=insert(tx,&step.title,step.lane,None,date)?;
                        assign(tx,id,Some((board.id,Some(step.column))))?;
                        ids.push(id);
                    }
                    for (id,step) in ids.iter().zip(steps) {
                        if let Some(index)=step.parent {
                            let parent=ids.get(index).ok_or(rusqlite::Error::InvalidQuery)?;
                            link(tx,*id,Some(*parent))?;
                        }
                    }
                }
                started=Some((board.id,ids));
            }
            Change::UndoStart(id,items)=>{
                for item in items {remove_created(tx,item)?;}
                tx.execute("DELETE FROM projects WHERE id=?1",[id])?;
            }
            Change::Project(id,name)=>{
                let inserted=tx.execute("INSERT INTO projects(id,name) VALUES (?1,?2) ON CONFLICT(id) DO NOTHING",(id,&name))?;
                if inserted==1{write_columns(tx,id,&workflow(0))?;}
                else{tx.execute("UPDATE projects SET name=?2 WHERE id=?1",(id,name))?;}
            }
            Change::RestoreCompletion(id,day)=>{
                // Undoing a reopen is not a new completion. Older profiles may
                // have no recorded day, and a repeat must not fire here.
                tx.execute("UPDATE todos SET completed=1 WHERE id=?1", [id])?;
                if let Some(day) = day {
                    tx.execute("INSERT OR REPLACE INTO completion_days(task,day) VALUES(?1,?2)", (id,day.to_string()))?;
                }
            }
            Change::Complete(id,done)=>{
                let next=complete(tx,id,done)?;
                if batch {
                    if let Some(next)=next {occurrences.insert(id,next);}
                } else {created=next;}
            }
            Change::Details(id, title, notes, tags) => {
                save_details(tx,id,&title,&notes,&tags)?;
            }
            Change::Edit(id, title, place, schedule) => {
                update_title(tx, id, &title)?;
                let period = place.lane.start(place.date).map(|d| d.to_string());
                tx.execute(
                    "UPDATE placements SET lane=?1,period=?2 WHERE item=?3",
                    (place.lane as usize, period, id),
                )?;
                set_schedule(tx, id, place.lane, schedule)?;
            }
        }
        }
        let incremental = refresh.is_some();
        let (items,projects) = if let Some(mut ids) = refresh {
            ids.extend(created);
            let mut items = Vec::with_capacity(ids.len());
            for id in ids {
                let row = read_items(tx,Some(id))?.pop().ok_or(rusqlite::Error::QueryReturnedNoRows)?;
                items.push(row);
            }
            (items,Vec::new())
        } else {
            (read(tx)?,projects(tx)?)
        };
        Ok(Saved{incremental,occurrences,items,projects,created,started})
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use Horizon::*;
    // cargo test --locked measure_task_refresh -- --ignored --nocapture
    #[test]
    #[ignore = "local SQLite performance comparison"]
    fn measure_task_refresh() {
        let dir = std::env::temp_dir().join(format!("hz-measure-{}", ids::new_id()));
        let day = "2026-12-20".parse().unwrap();
        let db = open(&dir, false, day).unwrap();
        for count in [1000, 10000] {
            db.with_transaction(|tx| -> Result<()> {
                let mut insert =
                    tx.prepare("INSERT INTO todos(id,title,sort_order) VALUES(?1,'Test task',?1)")?;
                let mut place =
                    tx.prepare("INSERT INTO placements(item,lane,notes) VALUES(?1,5,?2)")?;
                let notes = "x".repeat(4096);
                let start =
                    tx.query_row("SELECT count(*) FROM todos", [], |r| r.get::<_, i64>(0))?;
                for id in start + 1..=count {
                    insert.execute([id])?;
                    place.execute((id, &notes))?;
                }
                Ok(())
            })
            .unwrap();
            let mut items = load(&db).unwrap();
            let mut projects = load_projects(&db).unwrap();
            for incremental in [false, true] {
                let mut times = vec![];
                for n in 0..11 {
                    let t = std::time::Instant::now();
                    commit_inner(&db, Change::Priority(count, n % 2 == 0), incremental)
                        .unwrap()
                        .update(&mut items, &mut projects);
                    times.push(t.elapsed());
                }
                times.sort_unstable();
                eprintln!(
                    "{count} tasks, incremental={incremental}, median {:?}",
                    times[5]
                );
            }
        }
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn incremental_commit_refreshes_only_changed_rows_and_direct_progress() {
        let day = "2026-12-20".parse().unwrap();
        let dir = std::env::temp_dir().join(format!("hz-incremental-{}", ids::new_id()));
        let db = open(&dir, true, day).unwrap();
        let mut items = load(&db).unwrap();
        let mut projects = load_projects(&db).unwrap();
        let parent = items[0].id;
        let saved = commit_for_board(
            &db,
            Change::Create {
                title: "Repeat".into(),
                place: Placement::new(Today, day),
                parent: Some(parent),
                schedule: Schedule {
                    repeat: Repeat::Daily,
                    ..Default::default()
                },
                project: None,
            },
        )
        .unwrap();
        let child = saved.created.unwrap();
        assert_eq!(saved.items.len(), 2);
        saved.update(&mut items, &mut projects);
        let saved = commit_for_board(&db, Change::Complete(child, true)).unwrap();
        assert_eq!(saved.items.len(), 3);
        saved.update(&mut items, &mut projects);
        let saved = commit_for_board(&db, Change::Priority(child, true)).unwrap();
        assert_eq!(saved.items.len(), 1);
        saved.update(&mut items, &mut projects);
        let expected = load(&db).unwrap();
        assert_eq!(items.len(), expected.len());
        for (a, b) in items.iter().zip(expected) {
            assert_eq!(
                (a.id, a.done, a.progress, a.priority),
                (b.id, b.done, b.progress, b.priority)
            );
        }
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }
    fn create(title: String, place: Placement, parent: Option<i64>) -> Change {
        Change::Create {
            title,
            place,
            parent,
            schedule: Schedule::default(),
            project: None,
        }
    }

    fn apply(db: &Database, change: Change) -> Result<Vec<Item>> {
        let creating = matches!(change, Change::Create { .. });
        let Saved { items, created, .. } = commit(db, change)?;
        assert_eq!(created.is_some(), creating);
        if let Some(id) = created {
            assert_eq!(items.last().unwrap().id, id);
        }
        Ok(items)
    }
    #[test]
    fn moving_recurring_tasks_preserves_only_applicable_schedule_fields() {
        let root = std::env::temp_dir().join(format!("move-test-{}", ids::new_id()));
        let day: NaiveDate = "2028-02-29".parse().unwrap();
        let db = open(&root, false, day).unwrap();
        let place = Placement::new(Today, day);
        let schedule = Schedule {
            block: Some((540, 600)),
            repeat: Repeat::Monthly,
            anchor: Some(31),
        };
        let items = apply(
            &db,
            Change::Create {
                title: "Review".into(),
                place,
                parent: None,
                schedule,
                project: None,
            },
        )
        .unwrap();
        let task = &items[0];
        let renamed = apply(
            &db,
            task.edit(
                "Read".into(),
                place,
                Schedule {
                    anchor: None,
                    ..schedule
                },
            ),
        )
        .unwrap();
        assert_eq!(renamed[0].schedule, schedule);

        let tomorrow = Placement::new(Today, day.succ_opt().unwrap());
        let moved = apply(&db, renamed[0].move_to(tomorrow)).unwrap();
        assert_eq!(
            moved[0].schedule,
            Schedule {
                anchor: None,
                ..schedule
            }
        );
        let inbox = apply(&db, moved[0].move_to(Placement::new(Inbox, day))).unwrap();
        assert_eq!(inbox[0].schedule, Schedule::default());
        assert_eq!(inbox[0].title, "Read");
        let restored = apply(
            &db,
            Change::Edit(task.id, task.title.clone(), place, schedule),
        )
        .unwrap();
        assert_eq!(restored[0].schedule, schedule);
        assert!(place.matches(&restored[0]));
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn migrate_legacy_email_and_personal_notes_once() {
        let root = std::env::temp_dir().join(format!("legacy-mail-{}", ids::new_id()));
        let date = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let db = open(&root, false, date).unwrap();
        let id = apply(
            &db,
            create("Review".into(), Placement::new(Inbox, date), None),
        )
        .unwrap()[0]
            .id;
        db.with_transaction(|tx|->Result<()>{
            tx.execute_batch("ALTER TABLE placements ADD COLUMN email_html TEXT;
                DELETE FROM horizons_migrations WHERE version=8;
                INSERT INTO horizons_migrations VALUES(7);")?;
            tx.execute("UPDATE placements SET notes='My own edits', email_html='<p>Please <b>review</b></p>' WHERE item=?1",[id])?;
            Ok(())
        }).unwrap();
        drop(db);
        for _ in 0..2 {
            let db = open(&root, false, date).unwrap();
            let item = load(&db).unwrap().remove(0);
            assert!(item.notes.starts_with("My own edits"));
            assert_eq!(item.notes.matches("**review**").count(), 1);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn details_survive_reopen_and_scheduling() {
        let root = std::env::temp_dir().join(format!("details-test-{}", ids::new_id()));
        let date = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let db = open(&root, false, date).unwrap();
        let id = apply(
            &db,
            create("Idea".into(), Placement::new(Inbox, date), None),
        )
        .unwrap()[0]
            .id;
        apply(
            &db,
            Change::Details(id, "Review".into(), "a\nb".into(), "work, home".into()),
        )
        .unwrap();
        drop(db);
        let db = open(&root, false, date).unwrap();
        let saved = load(&db).unwrap();
        assert_eq!(saved[0].title, "Review");
        assert_eq!(saved[0].lane, Inbox);
        let items = apply(
            &db,
            Change::Edit(
                id,
                "Review".into(),
                Placement::new(Today, date),
                Schedule::default(),
            ),
        )
        .unwrap();
        assert_eq!(items[0].notes, "a\nb");
        assert_eq!(items[0].tags, "work, home");
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn inbox_round_trip_and_scheduling() {
        let root = std::env::temp_dir().join(format!("inbox-test-{}", ids::new_id()));
        let date = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let db = open(&root, true, date).unwrap();
        let original = load(&db).unwrap();
        let parent = original.iter().find(|i| i.lane == Week).unwrap().id;
        let inbox = Placement::new(Inbox, date);
        let items = apply(&db, create("Idea".into(), inbox, Some(parent))).unwrap();
        let id = items.last().unwrap().id;
        drop(db);
        let db = open(&root, true, date).unwrap();
        let saved = load(&db).unwrap();
        assert_eq!(saved.len(), original.len() + 1);
        assert_eq!(saved.iter().filter(|i| inbox.matches(i)).count(), 1);
        assert!(!Placement::new(Lifetime, date).matches(saved.last().unwrap()));
        let day = Placement::new(Today, date);
        let scheduled = apply(
            &db,
            Change::Edit(id, "Idea".into(), day, Schedule::default()),
        )
        .unwrap();
        assert!(day.matches(scheduled.last().unwrap()));
        assert_eq!(scheduled.last().unwrap().parent, Some(parent));
        assert!(!scheduled.iter().any(|i| inbox.matches(i)));
        apply(&db, Change::Complete(id, true)).unwrap();
        let back = apply(
            &db,
            Change::Edit(id, "Idea".into(), inbox, Schedule::default()),
        )
        .unwrap();
        let idea = back.last().unwrap();
        assert!(inbox.matches(idea) && idea.done);
        assert_eq!(idea.id, id);
        assert_eq!(idea.parent, Some(parent));
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn schedule_across_year_and_undo() {
        let root = std::env::temp_dir().join(format!("calendar-test-{}", ids::new_id()));
        let day = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        let db = open(&root, false, day).unwrap();
        let weekly = Placement::new(Week, day);
        let parent = apply(&db, create("Paper".into(), weekly, None)).unwrap()[0].id;
        let id = apply(&db, create("Review".into(), weekly, Some(parent))).unwrap()[1].id;
        assert_eq!(Week.start(day).unwrap().to_string(), "2026-12-28");
        let edit = |lane, date| {
            Change::Edit(
                id,
                "Read".into(),
                Placement::new(lane, date),
                Schedule::default(),
            )
        };
        apply(&db, edit(Today, day)).unwrap();
        let tomorrow = day.succ_opt().unwrap();
        apply(&db, edit(Today, tomorrow)).unwrap();
        drop(db);
        let db = open(&root, false, day).unwrap();
        let saved = load(&db).unwrap();
        assert!(Placement::new(Today, tomorrow).matches(&saved[1]));
        assert_eq!(saved[1].parent, Some(parent));
        assert!(weekly.matches(&apply(&db, edit(Week, day)).unwrap()[1]));
        assert_eq!(
            apply(&db, Change::RemoveCreated(id)).unwrap()[0].progress,
            (0, 0)
        );
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn monday_and_leap_day() {
        let date = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        assert_eq!(Week.subtitle(date), "30 Dec – 5 Jan");
        assert_eq!(
            Month
                .start(NaiveDate::from_ymd_opt(2024, 2, 29).unwrap())
                .unwrap()
                .day(),
            1
        );
        assert_eq!(Lifetime.start(date), None);
    }

    #[test]
    fn isolated_round_trip() {
        let root = std::env::temp_dir().join(format!("horizons-test-{}", ids::new_id()));
        let day = NaiveDate::from_ymd_opt(2026, 4, 15).unwrap();
        let personal = profile(&root, false);
        let demo = profile(&root, true);
        let samples = open(&demo, true, day).unwrap();
        let initial = load(&samples).unwrap();
        assert_eq!(initial.len(), 17);
        let intro = initial
            .iter()
            .find(|i| i.title == "Write introduction")
            .unwrap();
        assert_eq!(intro.progress, (1, 2));
        let child = initial
            .iter()
            .find(|i| i.parent == Some(intro.id) && !i.done)
            .unwrap();
        let items = apply(&samples, Change::Complete(child.id, true)).unwrap();
        let updated = items.iter().find(|i| i.id == intro.id).unwrap();
        assert_eq!(updated.progress, (2, 2));
        assert!(!updated.done);
        drop(samples);
        let db = open(&personal, false, day).unwrap();
        assert!(load(&db).unwrap().is_empty());
        let created = apply(&db, create("Draft".into(), Placement::new(Week, day), None)).unwrap();
        let id = created[0].id;
        apply(
            &db,
            Change::Edit(
                id,
                "Proposal".into(),
                Placement::new(Today, day),
                Schedule::default(),
            ),
        )
        .unwrap();
        apply(&db, Change::Complete(id, true)).unwrap();
        assert!(
            apply(
                &db,
                create("Invalid".into(), Placement::new(Today, day), Some(-1))
            )
            .is_err()
        );
        assert_eq!(
            db.with_connection(
                |c| c.query_row("SELECT count(*) FROM todos", [], |r| r.get::<_, usize>(0))
            )
            .unwrap(),
            1
        );
        drop(db);
        let saved = load(&open(&personal, false, day).unwrap()).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].lane, Today);
        assert_eq!(saved[0].id, id);
        assert!(saved[0].done);
        assert_eq!(saved[0].title, "Proposal");
        assert_eq!(
            load(&open(&demo, true, day).unwrap()).unwrap().len(),
            initial.len()
        );
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn trash_survives_restart_and_skips_only_cyclic_links() {
        let root = std::env::temp_dir().join(format!("cycle-{}", ids::new_id()));
        let day = "2027-02-01".parse().unwrap();
        let db = open(&root, false, day).unwrap();
        let add = |name: &str, parent| {
            apply(&db, create(name.into(), Placement::new(Today, day), parent))
                .unwrap()
                .last()
                .unwrap()
                .id
        };
        let a = add("A", None);
        let b = add("B", Some(a));
        let c = add("C", Some(b));
        let d = add("D", Some(b));
        apply(&db, Change::Delete(b)).unwrap();
        drop(db);
        let db = open(&root, false, day).unwrap();
        assert_eq!(recovery::trash(&db).unwrap(), vec![(b, "B".into())]);
        apply(&db, Change::Link(a, Some(c))).unwrap();
        let items = apply(&db, Change::Restore(b, vec![])).unwrap();
        assert!(recovery::trash(&db).unwrap().is_empty());
        let parent = |id| items.iter().find(|i| i.id == id).unwrap().parent;
        assert_eq!(
            (parent(a), parent(b), parent(c), parent(d)),
            (Some(c), Some(a), None, Some(b))
        );
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn link_delete_restore_preserves_dates_and_progress() {
        let root = std::env::temp_dir().join(format!("links-{}", ids::new_id()));
        let day = "2027-02-01".parse().unwrap();
        let db = open(&root, false, day).unwrap();
        let add = |name: &str, lane| {
            apply(&db, create(name.into(), Placement::new(lane, day), None))
                .unwrap()
                .last()
                .unwrap()
                .id
        };
        let (a, b, c) = (add("A", Year), add("B", Month), add("C", Today));
        apply(&db, Change::Link(b, Some(a))).unwrap();
        apply(&db, Change::Link(c, Some(b))).unwrap();
        assert!(apply(&db, Change::Link(a, Some(c))).is_err());
        assert!(apply(&db, Change::Link(a, Some(a))).is_err());
        apply(&db, Change::Complete(c, true)).unwrap();
        let before = load(&db).unwrap();
        assert_eq!(before[1].progress, (1, 1));
        let deleted = apply(&db, Change::Delete(b)).unwrap();
        assert_eq!(deleted.len(), 2);
        assert_eq!(deleted[0].progress, (0, 0));
        assert_eq!((deleted[1].parent, deleted[1].period), (None, Some(day)));
        let restored = apply(&db, Change::Restore(b, vec![c])).unwrap();
        assert_eq!(restored[1].parent, Some(a));
        assert_eq!(restored[1].progress, (1, 1));
        let unlinked = apply(&db, Change::Link(c, None)).unwrap();
        assert_eq!(unlinked[1].progress, (0, 0));
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn recurring_blocks_stay_on_board_and_undo_atomically() {
        let root = std::env::temp_dir().join(format!("blocks-{}", ids::new_id()));
        let day: NaiveDate = "2028-01-31".parse().unwrap();
        let db = open(&root, false, day).unwrap();
        let save = |change| commit(&db, change).unwrap();
        save(Change::Project(10, Some("Work".into())));
        let parent = save(create("Project".into(), Placement::new(Year, day), None))
            .created
            .unwrap();
        let schedule = Schedule {
            repeat: Repeat::Monthly,
            block: Some((510, 570)),
            anchor: None,
        };
        let id = commit(
            &db,
            Change::Create {
                title: "Review".into(),
                place: Placement::new(Today, day),
                parent: Some(parent),
                schedule,
                project: Some((10, None)),
            },
        )
        .unwrap()
        .created
        .unwrap();
        let second = save(Change::Complete(id, true)).created.unwrap();
        save(Change::Complete(id, false));
        assert!(save(Change::Complete(id, true)).created.is_none());
        let items = load(&db).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[2].period.unwrap().to_string(), "2028-02-29");
        assert_eq!(items[2].schedule.block, schedule.block);
        assert_eq!(items[2].parent, Some(parent));
        assert_eq!(items[2].project, Some(10));
        let third = save(Change::Complete(second, true));
        assert_eq!(third.items[3].period.unwrap().to_string(), "2028-03-31");
        let undone = save(Change::UndoOccurrence(second, third.created.unwrap()));
        assert!(!undone.items[2].done);
        assert_eq!(undone.items.len(), 3);
        save(Change::Project(10, Some("Research".into())));
        drop(db);
        let db = open(&root, false, day).unwrap();
        assert_eq!(load_projects(&db).unwrap()[0].name, "Research");
        let items = apply(&db, Change::Assign(second, None)).unwrap();
        assert_eq!(items[2].project, None);
        assert_eq!(items[1].project, Some(10));
        assert_eq!(items[2].schedule.repeat, Repeat::Monthly);
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod board_tests {
    use super::*;
    #[test]
    fn migrate_board_and_move_cards_without_rescheduling() {
        let root = std::env::temp_dir().join(format!("kanban-test-{}", ids::new_id()));
        let date: NaiveDate = "2027-01-18".parse().unwrap();
        let db = open(&root, false, date).unwrap();
        let schedule = Schedule {
            block: Some((480, 510)),
            repeat: Repeat::Weekly,
            anchor: None,
        };
        let item = commit(
            &db,
            Change::Create {
                title: "Review".into(),
                place: Placement::new(Horizon::Today, date),
                parent: None,
                schedule,
                project: None,
            },
        )
        .unwrap()
        .created
        .unwrap();
        // Reproduce a v4 project with one assigned, scheduled task.
        db.with_transaction(|tx| -> Result<()> {
            tx.execute_batch(
                "DROP TABLE board_columns;
                ALTER TABLE placements DROP COLUMN board_column;
                ALTER TABLE placements DROP COLUMN deadline;
                ALTER TABLE template_steps DROP COLUMN board_column;
                ALTER TABLE placements DROP COLUMN notes;
                ALTER TABLE placements DROP COLUMN tags;
                DELETE FROM horizons_migrations WHERE version>=5;
                INSERT INTO projects(id,name,style) VALUES (10,'Research',1);
                UPDATE placements SET project=10;",
            )?;
            Ok(())
        })
        .unwrap();
        drop(db);
        let db = open(&root, false, date).unwrap();
        let save = |change| commit(&db, change).unwrap();
        let mut cols = load_projects(&db).unwrap().remove(0).columns;
        assert_eq!(cols.len(), 5);
        assert_eq!(load(&db).unwrap()[0].column, Some(0));
        save(Change::Deadline(item, Some(date)));
        let moved = save(Change::Assign(item, Some((10, Some(2)))));
        assert_eq!(moved.items[0].column, Some(2));
        assert!(!moved.items[0].done);
        cols.swap(0, 2);
        cols[0].color = 5;
        cols[0].collapsed = true;
        cols[0].name = "Drafts".into();
        save(Change::Layout(10, cols.clone(), vec![]));
        let persisted = load_projects(&db).unwrap().remove(0).columns;
        assert_eq!(persisted[0].name, "Drafts");
        assert_eq!(persisted[0].color, 5);
        assert!(persisted[0].collapsed);
        let deleted = save(Change::Layout(10, cols[1..].to_vec(), vec![]));
        assert_eq!(deleted.items[0].column, Some(1));
        save(Change::Layout(10, cols, vec![(item, 2)]));
        assert!(commit(&db, Change::Assign(item, Some((10, Some(99))))).is_err());
        let next = save(Change::Complete(item, true));
        assert_eq!(next.items[1].column, Some(2));
        assert_eq!(next.items[1].deadline, None);
        save(Change::UndoOccurrence(item, next.created.unwrap()));
        drop(db);
        let db = open(&root, false, date).unwrap();
        let items = load(&db).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].column, Some(2));
        assert_eq!(items[0].period, Some(date));
        assert_eq!(items[0].deadline, Some(date));
        assert_eq!(items[0].schedule, schedule);
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn template_snapshot_and_atomic_board_undo() {
        let root = std::env::temp_dir().join(format!("board-test-{}", ids::new_id()));
        let date = "2026-12-19".parse().unwrap();
        let db = open(&root, false, date).unwrap();
        let board = |id| Project {
            id,
            name: format!("Board {id}"),
            style: 3,
            columns: workflow(3),
            favourite: false,
            archived: false,
            template: None,
        };
        let steps = vec![
            Step {
                title: "Read".into(),
                column: 2,
                lane: Horizon::Week,
                parent: Some(1),
            },
            Step {
                title: "Learn".into(),
                column: 0,
                lane: Horizon::Year,
                parent: None,
            },
        ];
        let save = |change| commit(&db, change).unwrap();
        let template = Project {
            template: Some(steps),
            ..board(1)
        };
        assert!(save(Change::Start(template, vec![], date)).items.is_empty());
        let saved = load_projects(&db).unwrap().pop().unwrap().template.unwrap();
        let result = save(Change::Start(board(2), saved, date));
        assert_eq!(result.items[0].column, Some(2));
        assert_eq!(result.items[0].parent, Some(result.items[1].id));
        assert_eq!(result.items[0].period, Horizon::Week.start(date));
        assert_eq!(result.items[1].progress, (0, 1));
        assert!(result.items.iter().all(|i| i.project == Some(2) && !i.done));
        let archived = save(Change::Organise(2, true, true));
        assert!(
            archived
                .projects
                .iter()
                .any(|b| b.id == 2 && b.archived && b.favourite && b.style == 3)
        );
        assert_eq!(archived.items.len(), 2);
        save(Change::Organise(2, false, false));
        let (id, items) = result.started.unwrap();
        let undone = save(Change::UndoStart(id, items));
        assert!(undone.items.is_empty());
        assert_eq!(undone.projects.len(), 1);
        assert!(save(Change::UndoStart(1, vec![])).projects.is_empty());
        let invalid = Step {
            title: "Invalid".into(),
            column: 0,
            lane: Horizon::Inbox,
            parent: Some(9),
        };
        assert!(commit(&db, Change::Start(board(3), vec![invalid], date)).is_err());
        assert!(load_projects(&db).unwrap().is_empty());
        assert!(load(&db).unwrap().is_empty());
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }
}
