mod backup;
mod conflicts;
mod messages;
mod random;
mod sessions;

use super::*;
use crate::{
    application::{Commands, PreparedCommand},
    domain::{Change as Edit, Horizon, Item, Placement, Project, Repeat, Schedule, workflow},
    store,
};
use chrono::NaiveDate;

const START: i64 = 1_800_000_000_000;

fn day() -> NaiveDate {
    "2027-01-13".parse().unwrap()
}

/// One device with its own profile, Undo history and clock.
struct Device {
    dir: tempfile::TempDir,
    db: Database,
    commands: Commands,
}

impl Device {
    fn with(demo: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db = store::open(dir.path(), demo, day()).unwrap();
        enable(&db).unwrap();
        let device = Self {
            dir,
            db,
            commands: Commands::default(),
        };
        device.clock(START);
        device
    }

    fn new() -> Self {
        Self::with(false)
    }

    fn clock(&self, at: i64) {
        self.db
            .with_connection(|c| c.execute("UPDATE sync_state SET clock=?1", [at]))
            .unwrap();
    }

    fn try_edit(&mut self, change: Edit) -> rusqlite::Result<Option<i64>> {
        let (mut items, mut boards) = store::read_snapshot(&self.db, true)?;
        let command = PreparedCommand::new(change, &items, &boards, day());
        let committed = command.execute(&self.db)?;
        let outcome = committed.outcomes().last().copied().unwrap_or_default();
        self.commands.apply(committed, &mut items, &mut boards);
        Ok(outcome.created.or(outcome.occurrence))
    }

    /// Make an edit the way the desktop does, at a time in milliseconds.
    fn edit(&mut self, at: i64, change: Edit) -> Option<i64> {
        self.clock(START + at);
        self.try_edit(change).unwrap()
    }

    fn try_undo(&mut self) -> rusqlite::Result<bool> {
        let Some(command) = self.commands.undo() else {
            return Ok(false);
        };
        let (mut items, mut boards) = store::read_snapshot(&self.db, true)?;
        let committed = command.execute(&self.db)?;
        self.commands.apply(committed, &mut items, &mut boards);
        Ok(true)
    }

    fn undo(&mut self, at: i64) {
        self.clock(START + at);
        assert!(self.try_undo().unwrap());
    }

    fn add(&mut self, at: i64, title: &str) -> i64 {
        self.edit(at, create(title)).unwrap()
    }

    fn board(&mut self, at: i64, name: &str, style: usize) -> i64 {
        let id = crate::Workspace::new_id();
        self.edit(at, Edit::Start(project(id, name, style), vec![], day()));
        id
    }

    fn items(&self) -> Vec<Item> {
        store::load(&self.db).unwrap()
    }

    fn item(&self, id: i64) -> Item {
        self.find(id).expect("task is missing")
    }

    fn find(&self, id: i64) -> Option<Item> {
        self.items().into_iter().find(|i| i.id == id)
    }

    fn boards(&self) -> Vec<Project> {
        store::load_projects(&self.db).unwrap()
    }

    fn titles(&self) -> Vec<String> {
        self.items().into_iter().map(|i| i.title).collect()
    }

    /// What another device would send this one.
    fn missing(&self, from: &Device) -> Message {
        let copy = session(&self.db).unwrap().copy;
        changes(&from.db, &copy, &cursors(&self.db).unwrap()).unwrap()
    }

    /// Every synced value, including Trash and removed boards. Row numbers are
    /// local, so tasks appear in their order instead.
    fn planner(&self) -> Vec<String> {
        let mut rows = Vec::new();
        self.db
            .with_connection(|c| {
                for sql in [
                    "SELECT 'task',id,title,completed,(SELECT day FROM completion_days WHERE task=id),
                        lane,period,parent,project,board_column,removed,cadence,anchor,starts,ends,
                        previous,deadline,notes,tags,EXISTS(SELECT 1 FROM priorities WHERE item=id),
                        (SELECT extra_days FROM task_spans WHERE task=id)
                     FROM todos JOIN placements ON item=id ORDER BY sort_order,id",
                    "SELECT 'board',id,name,style,favourite,archived FROM projects ORDER BY id",
                    "SELECT 'column',project,col,name,color,collapsed FROM board_columns
                     ORDER BY project,position",
                    "SELECT 'step',project,position,title,lane,parent,board_column
                     FROM template_steps ORDER BY project,position",
                    "SELECT 'note',lane,start,note FROM period_notes ORDER BY lane,start",
                    "SELECT 'link',owner,child FROM deleted_links
                     WHERE owner IN (SELECT item FROM placements)
                     AND child IN (SELECT item FROM placements) ORDER BY owner,child",
                ] {
                    let mut query = c.prepare(sql)?;
                    let width = query.column_count();
                    let mut found = query.query([])?;
                    while let Some(row) = found.next()? {
                        let cells: Vec<_> = (0..width)
                            .map(|i| format!("{:?}", row.get_unwrap::<_, rusqlite::types::Value>(i)))
                            .collect();
                        rows.push(cells.join(" "));
                    }
                }
                Ok(())
            })
            .unwrap();
        rows
    }

    /// Rules that Bearing relies on but a merge could break.
    fn check(&self) {
        self.db
            .with_connection(|c| {
                assert!(!c.prepare("PRAGMA foreign_key_check")?.exists([])?);
                store::revisions::validate(c)?;
                for (rule, sql) in [
                    (
                        "a parent is in Trash",
                        "SELECT 1 FROM placements a JOIN placements b ON a.parent=b.item WHERE b.removed=1",
                    ),
                    (
                        "a task is its own ancestor",
                        "WITH RECURSIVE up(start,at) AS (
                            SELECT item,parent FROM placements WHERE parent IS NOT NULL
                            UNION SELECT start,parent FROM up JOIN placements ON item=at WHERE parent IS NOT NULL)
                         SELECT 1 FROM up WHERE start=at",
                    ),
                    (
                        "a board has no columns",
                        "SELECT 1 FROM projects WHERE id NOT IN (SELECT project FROM board_columns)",
                    ),
                    (
                        "a task is in a missing column",
                        "SELECT 1 FROM placements WHERE removed=0 AND project IS NOT NULL AND NOT EXISTS(
                            SELECT 1 FROM board_columns b
                            WHERE b.project=placements.project AND col=board_column)",
                    ),
                    (
                        "two tasks share a position",
                        "SELECT 1 FROM placements JOIN todos ON item=id GROUP BY sort_order HAVING count(*)>1",
                    ),
                ] {
                    assert!(!c.prepare(sql)?.exists([])?, "{rule}");
                }
                Ok(())
            })
            .unwrap();
        self.items();
        self.boards();
        store::load_period_notes(&self.db).unwrap();
    }
}

fn project(id: i64, name: &str, style: usize) -> Project {
    Project {
        id,
        name: name.into(),
        style,
        columns: workflow(style),
        favourite: false,
        archived: false,
        template: None,
    }
}

fn create(title: &str) -> Edit {
    Edit::Create {
        title: title.into(),
        place: Placement::new(Horizon::Today, day()),
        parent: None,
        schedule: Schedule::default(),
        project: None,
    }
}

fn rename(item: &Item, title: &str) -> Edit {
    item.edit(title.into(), item.placement(day()), item.schedule)
}

fn write_notes(item: &Item, notes: &str) -> Edit {
    Edit::Details(item.id, item.title.clone(), notes.into(), item.tags.clone())
}

/// Send one device's changes to another, encoded as they would travel.
fn send(from: &Device, to: &Device) -> Received {
    let message = to.missing(from);
    let wire = serde_json::to_string(&message).unwrap();
    let received = receive(&to.db, &serde_json::from_str(&wire).unwrap()).unwrap();
    to.check();
    // Merged rows must not count as edits made on the receiving device.
    assert!(
        !to.db
            .with_connection(|c| c.prepare("SELECT 1 FROM sync_dirty")?.exists([]))
            .unwrap()
    );
    received
}

fn sync(a: &Device, b: &Device) {
    send(a, b);
    send(b, a);
    assert_eq!(a.planner(), b.planner());
}
