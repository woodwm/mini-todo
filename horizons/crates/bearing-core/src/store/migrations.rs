use super::mutations::{insert, write_columns};
use crate::domain::{Horizon, workflow};
use chrono::NaiveDate;
use mini_todo_core::Database;
use rusqlite::{Connection, OpenFlags, Result, Transaction};
use std::path::Path;

pub const VERSION: i64 = 9;

pub(super) fn profile_version(path: &Path) -> std::result::Result<i64, String> {
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| e.to_string())?;
    version(&c).map_err(|e| e.to_string())
}

pub(super) fn open(
    dir: &Path,
    demo: bool,
    date: NaiveDate,
    guard: std::fs::File,
) -> std::result::Result<Database, String> {
    let path = dir.join("data.db");
    // Database::open also runs shared migrations and changes journal mode. Reject
    // newer Bearing profiles before allowing it to touch the database.
    if path.try_exists().map_err(|e| e.to_string())? {
        let found = profile_version(&path)?;
        if found > VERSION {
            return Err(format!(
                "Bearing schema {found} is newer than supported version {VERSION}"
            ));
        }
    }
    let db = Database::open_with_file_guard(&path, guard)?;
    db.with_transaction(|tx| migrate(tx, demo, date))
        .map_err(|e| e.to_string())?;
    Ok(db)
}

fn version(c: &Connection) -> Result<i64> {
    if !c
        .prepare("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='horizons_migrations'")?
        .exists([])?
    {
        return Ok(0);
    }
    c.query_row(
        "SELECT coalesce(max(version),0) FROM horizons_migrations",
        [],
        |r| r.get(0),
    )
}

pub(crate) fn migrate(tx: &Transaction<'_>, demo: bool, date: NaiveDate) -> Result<()> {
    let version = version(tx)?;
    if !(0..=VERSION).contains(&version) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    if version == VERSION {
        return super::revisions::validate(tx);
    }
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS horizons_migrations(version INTEGER PRIMARY KEY)",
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
    }
    if version < 2 {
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
    if version < 3 {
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
        tx.execute_batch(
            "ALTER TABLE projects ADD COLUMN style INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE projects ADD COLUMN favourite INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE projects ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;
                CREATE TABLE template_steps(
                    project INTEGER REFERENCES projects(id) ON DELETE CASCADE,
                    position INTEGER, title TEXT NOT NULL, lane INTEGER CHECK(lane BETWEEN 0 AND 5),
                    parent INTEGER, PRIMARY KEY(project,position));
                INSERT INTO horizons_migrations VALUES (4);",
        )?;
    }
    if version < 5 {
        tx.execute_batch(
            "CREATE TABLE board_columns(
                project INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                col INTEGER NOT NULL, position INTEGER NOT NULL, name TEXT NOT NULL,
                color INTEGER NOT NULL, collapsed INTEGER NOT NULL, PRIMARY KEY(project,col));
                ALTER TABLE placements ADD COLUMN board_column INTEGER;
                ALTER TABLE placements ADD COLUMN deadline TEXT;
                ALTER TABLE template_steps ADD COLUMN board_column INTEGER NOT NULL DEFAULT 0;
                UPDATE placements SET board_column=0 WHERE project IS NOT NULL;
                INSERT INTO horizons_migrations VALUES(5);",
        )?;
        let boards = tx
            .prepare("SELECT id,style FROM projects")?
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, usize>(1)?)))?
            .collect::<Result<Vec<_>>>()?;
        for (id, style) in boards {
            write_columns(tx, id, &workflow(style))?;
        }
    }
    if version < 6 {
        tx.execute_batch(
            "ALTER TABLE placements ADD COLUMN notes TEXT NOT NULL DEFAULT '';
                ALTER TABLE placements ADD COLUMN tags TEXT NOT NULL DEFAULT '';
                INSERT INTO horizons_migrations VALUES(6);",
        )?;
    }
    if version == 7 {
        // Keep personal edits and import any distinct message into the same document.
        let legacy = tx
            .prepare("SELECT item,notes,email_html FROM placements WHERE email_html IS NOT NULL")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>>>()?;
        for (id, notes, html) in legacy {
            let markdown = crate::reader::migrate(&notes, &html);
            tx.execute(
                "UPDATE placements SET notes=?1 WHERE item=?2",
                (markdown, id),
            )?;
        }
        tx.execute_batch("ALTER TABLE placements DROP COLUMN email_html;")?;
    }
    tx.execute_batch("CREATE TABLE IF NOT EXISTS priorities(item INTEGER PRIMARY KEY REFERENCES todos(id) ON DELETE CASCADE);")?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS horizons_preferences(name TEXT PRIMARY KEY,value TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS deleted_links(owner INTEGER, child INTEGER, PRIMARY KEY(owner,child));")?;
    if version < 8 {
        tx.execute_batch("INSERT INTO horizons_migrations VALUES (8);")?;
    }
    // Inbox, schedules and boards need the current schema. Seed only new demos,
    // before deriving the initial task and project revisions.
    if version == 0 && demo {
        seed(tx, date)?;
    }
    super::revisions::initialize(tx)?;
    tx.execute("INSERT INTO horizons_migrations VALUES(?1)", [VERSION])?;
    super::revisions::validate(tx)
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
    let reading = add("Read two papers", Today, Some(intro))?;
    let training = add("Run 5 km", Today, Some(run))?;
    add("Call Mum", Today, None)?;
    let refs = add("Collect references", Today, Some(intro))?;
    c.execute(
        "UPDATE todos SET completed=1 WHERE id IN (?1,?2)",
        (tickets, refs),
    )?;
    add("Renew library card", Inbox, None)?;
    add("Order printer paper", Inbox, None)?;
    let booking = add("Confirm hotel booking", Inbox, None)?;
    for (id, start, end) in [(reading, 540, 600), (training, 1020, 1065)] {
        c.execute(
            "UPDATE placements SET starts=?2, ends=?3 WHERE item=?1",
            (id, start, end),
        )?;
    }
    let future = |offset| {
        day.checked_add_days(chrono::Days::new(offset))
            .ok_or(rusqlite::Error::InvalidQuery)
    };
    let route = insert(c, "Choose a walking route", Today, Some(kyoto), future(1)?)?;
    let map = insert(c, "Download offline maps", Today, Some(kyoto), future(2)?)?;
    c.execute(
        "UPDATE placements SET deadline=?2 WHERE item=?1",
        (booking, future(3)?.to_string()),
    )?;

    c.execute(
        "INSERT INTO projects(name,style) VALUES('Kyoto trip',5)",
        [],
    )?;
    let board = c.last_insert_rowid();
    let columns = workflow(5);
    write_columns(c, board, &columns)?;
    for (task, column) in [(route, 0), (map, 0), (booking, 1)] {
        c.execute(
            "UPDATE placements SET project=?2, board_column=?3 WHERE item=?1",
            (task, board, columns[column].id),
        )?;
    }
    Ok(())
}
