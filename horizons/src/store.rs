use chrono::{Datelike, Days, NaiveDate};
use mini_todo_core::{Database, ids};
use rusqlite::{Connection, Result};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

#[derive(Debug)]
pub struct Item {
    pub id: i64,
    pub title: String,
    pub lane: Horizon,
    pub done: bool,
    pub period: Option<NaiveDate>,
    pub parent: Option<i64>,
    pub progress: (usize, usize),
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
    pub fn placement(&self, fallback: NaiveDate) -> Placement {
        Placement::new(self.lane, self.period.unwrap_or(fallback))
    }
}

#[derive(Clone)]
pub enum Change {
    Create(String, Placement, Option<i64>),
    Complete(i64, bool),
    Edit(i64, String, Placement),
    RemoveCreated(i64),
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
    let mut statement = c.prepare(
        "WITH progress AS (
            SELECT parent AS owner, sum(completed) AS done, count(*) AS total
            FROM placements JOIN todos ON item=id WHERE parent IS NOT NULL GROUP BY parent
        )
        SELECT id,title,lane,completed,period,parent,coalesce(done,0),coalesce(total,0)
        FROM todos JOIN placements ON item=id LEFT JOIN progress ON owner=id
        ORDER BY sort_order,id",
    )?;
    statement
        .query_map([], |r| {
            Ok(Item {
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
                progress: (r.get(6)?, r.get(7)?),
            })
        })?
        .collect()
}

pub fn load(db: &Database) -> Result<Vec<Item>> {
    db.with_connection(read)
}

// Task fields and their placement are committed together. A failed refresh rolls back the write.
pub fn apply(db: &Database, change: Change) -> Result<(Vec<Item>, Option<i64>)> {
    db.with_transaction(|tx|{
        let mut created=None;
        match change {
            Change::Create(title,Placement{lane,date},parent)=>{created=Some(insert(tx,&title,lane,parent,date)?);}
            Change::RemoveCreated(id) => {
                tx.execute("DELETE FROM placements WHERE item=?1",[id])?;
                tx.execute("DELETE FROM todos WHERE id=?1",[id])?;
            }
            Change::Complete(id,done)=>{tx.execute("UPDATE todos SET completed=?1, updated_at=datetime('now','localtime') WHERE id=?2",(done,id))?;}
            Change::Edit(id,title,Placement{lane,date})=>{
                tx.execute("UPDATE todos SET title=?1,updated_at=datetime('now','localtime') WHERE id=?2",(title,id))?;
                tx.execute("UPDATE placements SET lane=?1,period=?2 WHERE item=?3",(lane as usize,lane.start(date).map(|d|d.to_string()),id))?;
            }
        }
        Ok((read(tx)?,created))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use Horizon::*;
    fn apply(db: &Database, change: Change) -> Result<Vec<Item>> {
        let creating = matches!(change, Change::Create(..));
        let (items, created) = super::apply(db, change)?;
        assert_eq!(created.is_some(), creating);
        if let Some(id) = created {
            assert_eq!(items.last().unwrap().id, id);
        }
        Ok(items)
    }
    #[test]
    fn inbox_round_trip_and_scheduling() {
        let root = std::env::temp_dir().join(format!("inbox-test-{}", ids::new_id()));
        let date = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let db = open(&root, true, date).unwrap();
        let original = load(&db).unwrap();
        let parent = original.iter().find(|i| i.lane == Week).unwrap().id;
        let inbox = Placement::new(Inbox, date);
        let items = apply(&db, Change::Create("Idea".into(), inbox, Some(parent))).unwrap();
        let id = items.last().unwrap().id;
        drop(db);
        let db = open(&root, true, date).unwrap();
        let saved = load(&db).unwrap();
        assert_eq!(saved.len(), original.len() + 1);
        assert_eq!(saved.iter().filter(|i| inbox.matches(i)).count(), 1);
        assert!(!Placement::new(Lifetime, date).matches(saved.last().unwrap()));
        let day = Placement::new(Today, date);
        let scheduled = apply(&db, Change::Edit(id, "Idea".into(), day)).unwrap();
        assert!(day.matches(scheduled.last().unwrap()));
        assert_eq!(scheduled.last().unwrap().parent, Some(parent));
        assert!(!scheduled.iter().any(|i| inbox.matches(i)));
        apply(&db, Change::Complete(id, true)).unwrap();
        let back = apply(&db, Change::Edit(id, "Idea".into(), inbox)).unwrap();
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
        let parent = apply(&db, Change::Create("Paper".into(), weekly, None)).unwrap()[0].id;
        let id = apply(&db, Change::Create("Review".into(), weekly, Some(parent))).unwrap()[1].id;
        assert_eq!(Week.start(day).unwrap().to_string(), "2026-12-28");
        let edit = |lane, date| Change::Edit(id, "Read".into(), Placement::new(lane, date));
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
        let created = apply(
            &db,
            Change::Create("Draft".into(), Placement::new(Week, day), None),
        )
        .unwrap();
        let id = created[0].id;
        apply(
            &db,
            Change::Edit(id, "Proposal".into(), Placement::new(Today, day)),
        )
        .unwrap();
        apply(&db, Change::Complete(id, true)).unwrap();
        assert!(
            apply(
                &db,
                Change::Create("Invalid".into(), Placement::new(Today, day), Some(-1))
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
}
