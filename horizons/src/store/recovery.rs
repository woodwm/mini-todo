use super::{
    load, load_projects,
    queries::{projects, read},
};
use chrono::Local;
use mini_todo_core::Database;
use rusqlite::{Connection, Result};
use rusqlite::{
    DatabaseName, OpenFlags,
    backup::{Backup, StepResult},
};
use std::path::{Path, PathBuf};
use std::{fs, io::Write};

type Outcome<T> = std::result::Result<T, String>;

pub fn directory(db: &Database) -> Outcome<PathBuf> {
    db.with_connection(|c| {
        c.path()
            .and_then(|s| Path::new(s).parent())
            .map(Path::to_owned)
            .ok_or(rusqlite::Error::InvalidPath(PathBuf::new()))
    })
    .map_err(|e| e.to_string())
}

pub fn trash(db: &Database) -> Result<Vec<(i64, String)>> {
    db.with_connection(|c|c.prepare("SELECT item,title FROM placements JOIN todos ON item=id WHERE removed=1 ORDER BY sort_order DESC")?
        .query_map([],|r|Ok((r.get(0)?,r.get(1)?)))?.collect())
}

pub fn preference(db: &Database, key: &str) -> Option<String> {
    db.with_connection(|c| {
        c.query_row(
            "SELECT value FROM horizons_preferences WHERE name=?1",
            [key],
            |r| r.get(0),
        )
    })
    .ok()
}

pub fn set(db: &Database, key: &str, value: &str) -> Result<()> {
    db.with_connection(|c| {
        c.execute(
            "INSERT OR REPLACE INTO horizons_preferences VALUES(?1,?2)",
            (key, value),
        )
        .map(|_| ())
    })
}

pub fn snapshots(db: &Database) -> Outcome<Vec<PathBuf>> {
    let dir = directory(db)?.join("Snapshots");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_type().map_err(|e| e.to_string())?.is_file()
            && entry.path().extension().is_some_and(|s| s == "db")
        {
            files.push(entry.path());
        }
    }
    files.sort_unstable_by(|a, b| b.cmp(a));
    Ok(files)
}

fn validate(c: &Connection) -> Result<()> {
    let integrity: String = c.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    let version: i64 = c.query_row("SELECT max(version) FROM horizons_migrations", [], |r| {
        r.get(0)
    })?;
    let invalid:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM placements WHERE lane NOT BETWEEN 0 AND 5 OR cadence NOT BETWEEN 0 AND 4) OR EXISTS(SELECT 1 FROM template_steps WHERE lane NOT BETWEEN 0 AND 5)",[],|r|r.get(0))?;
    if integrity != "ok"
        || version != 8
        || invalid
        || c.prepare("PRAGMA foreign_key_check")?.exists([])?
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    c.prepare("SELECT name,value FROM horizons_preferences")?;
    c.prepare("SELECT owner,child FROM deleted_links")?;
    read(c)?;
    projects(c)?;
    super::queries::period_notes(c)?;
    Ok(())
}

pub fn snapshot(db: &Database, kind: &str) -> Outcome<PathBuf> {
    let dir = directory(db)?.join("Snapshots");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!(
        "{} {kind}.db",
        Local::now().format("%Y-%m-%d %H-%M-%S%.6f")
    ));
    let temp = path.with_extension("partial");
    db.with_connection(|c| {
        c.backup(DatabaseName::Main, &temp, None)?;
        validate(&Connection::open_with_flags(
            &temp,
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?)
    })
    .map_err(|e| e.to_string())?;
    fs::rename(&temp, &path).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn daily(db: &Database) -> Outcome<()> {
    if preference(db, "daily").as_deref() == Some("off") {
        return Ok(());
    }
    let day = Local::now().format("%Y-%m-%d").to_string();
    let automatic: Vec<_> = snapshots(db)?
        .into_iter()
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .ends_with(" daily.db")
        })
        .collect();
    if automatic
        .iter()
        .any(|p| p.file_name().unwrap().to_string_lossy().starts_with(&day))
    {
        return Ok(());
    }
    snapshot(db, "daily")?;
    // Rotate only our dated automatic copies. Manual and safety copies stay.
    for old in automatic.iter().skip(6) {
        if old
            .file_stem()
            .and_then(|n| n.to_str())
            .is_some_and(|name| {
                chrono::NaiveDateTime::parse_from_str(name, "%Y-%m-%d %H-%M-%S%.f daily").is_ok()
            })
        {
            fs::remove_file(old).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub fn restore(db: &Database, path: &Path) -> Outcome<()> {
    if !snapshots(db)?.iter().any(|p| p == path) {
        return Err("Snapshot is missing".into());
    }
    let source = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| e.to_string())?;
    source.execute_batch("BEGIN").map_err(|e| e.to_string())?;
    validate(&source).map_err(|e| format!("Invalid Horizons backup: {e}"))?;
    snapshot(db, "before restore")?;
    // SQLite replaces the live database atomically, including WAL-backed data.
    db.with_connection(|live| {
        let mut dest = Connection::open_with_flags(
            live.path().ok_or(rusqlite::Error::InvalidQuery)?,
            OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?;
        let backup = Backup::new(&source, &mut dest)?;
        match backup.step(-1)? {
            StepResult::Done => Ok(()),
            _ => Err(rusqlite::Error::InvalidQuery),
        }
    })
    .map_err(|e| e.to_string())
}

fn csv(value: &str) -> String {
    let prefix = if value.trim_start().starts_with(['=', '+', '-', '@']) {
        "'"
    } else {
        ""
    };
    format!("\"{prefix}{}\"", value.replace('"', "\"\""))
}
pub fn export(db: &Database) -> Outcome<PathBuf> {
    let items = load(db).map_err(|e| e.to_string())?;
    let projects = load_projects(db).map_err(|e| e.to_string())?;
    let mut notes: Vec<_> = super::load_period_notes(db)
        .map_err(|e| e.to_string())?
        .into_iter()
        .collect();
    notes.sort_by_key(|(place, _)| (place.date, place.lane as usize));
    let dir = directory(db)?
        .join("Exports")
        .join(Local::now().format("%Y-%m-%d %H-%M-%S%.6f").to_string());
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let write = || -> std::io::Result<()> {
        let mut table = fs::File::create(dir.join("Tasks.csv"))?;
        let mut md = fs::File::create(dir.join("Tasks.md"))?;
        let mut data = Vec::new();
        writeln!(
            table,
            "ID,Title,Completed,Horizon,Period,Deadline,Priority,Board,Column,Parent,Tags,Notes,Time,Repeat,EndDate"
        )?;
        for i in items {
            let project = projects.iter().find(|p| Some(p.id) == i.project);
            let board = project.map(|p| p.name.as_str()).unwrap_or("");
            let column = project
                .and_then(|p| p.columns.iter().find(|c| Some(c.id) == i.column))
                .map(|c| c.name.as_str())
                .unwrap_or("");
            let period = i.period.map(|d| d.to_string()).unwrap_or_default();
            let end = i
                .day_range()
                .filter(|(a, b)| a != b)
                .map(|(_, b)| b.to_string())
                .unwrap_or_default();
            let deadline = i.deadline.map(|d| d.to_string()).unwrap_or_default();
            let parent = i.parent.map(|n| n.to_string()).unwrap_or_default();
            let time = i
                .schedule
                .block
                .map(|(s, e)| format!("{:02}:{:02}-{:02}:{:02}", s / 60, s % 60, e / 60, e % 60))
                .unwrap_or_default();
            let repeat = format!("{:?}", i.schedule.repeat);
            let lane = ["Day", "Week", "Month", "Year", "Lifetime", "Inbox"][i.lane as usize];
            writeln!(
                table,
                "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                i.id,
                csv(&i.title),
                i.done,
                lane,
                period,
                deadline,
                i.priority,
                csv(board),
                csv(column),
                parent,
                csv(&i.tags),
                csv(&i.notes),
                time,
                repeat,
                end
            )?;
            writeln!(
                md,
                "- [{}] {}\n\n  {} {} {} · {} {} · {}\n\n{}\n",
                if i.done { "x" } else { " " },
                i.title,
                lane,
                if end.is_empty() {
                    period.clone()
                } else {
                    format!("{period} – {end}")
                },
                time,
                board,
                column,
                i.tags,
                i.notes
            )?;
            data.push(serde_json::json!({"id":i.id.to_string(),"title":i.title,"completed":i.done,"horizon":lane,"period":period,"end_date":end,"deadline":deadline,"priority":i.priority,"parent":parent,"board":board,"column":column,"tags":i.tags,"notes":i.notes,"time":time,"repeat":repeat}));
        }
        serde_json::to_writer_pretty(fs::File::create(dir.join("Tasks.json"))?, &data)?;
        if !notes.is_empty() {
            let mut table = fs::File::create(dir.join("Period notes.csv"))?;
            let mut data = Vec::new();
            writeln!(table, "Horizon,Start,Note")?;
            writeln!(md, "## Period notes\n")?;
            for (place, note) in notes {
                let lane = format!("{:?}", place.lane);
                let start = place.date.to_string();
                writeln!(table, "{lane},{start},{}", csv(&note))?;
                writeln!(md, "- {lane} starting {start}: {note}")?;
                data.push(serde_json::json!({"horizon":lane,"start":start,"note":note}));
            }
            serde_json::to_writer_pretty(fs::File::create(dir.join("Period notes.json"))?, &data)?;
        }
        Ok(())
    };
    write().map_err(|e| e.to_string())?;
    Ok(dir)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::{
        domain::Change,
        store::{commit, open},
    };

    #[test]
    fn restore_preserves_safety_copy_and_rejects_bad_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let today = Local::now().date_naive();
        let db = open(dir.path(), true, today).unwrap();
        let before = load(&db).unwrap();
        let id = before[0].id;
        let original = snapshot(&db, "manual").unwrap();
        commit(
            &db,
            Change::Details(id, "Modified".into(), "Edited".into(), "work".into()),
        )
        .unwrap();
        let invalid = original.with_file_name("broken.db");
        fs::write(&invalid, "broken").unwrap();
        assert!(restore(&db, &invalid).is_err());
        assert_eq!(load(&db).unwrap()[0].title, "Modified");
        restore(&db, &original).unwrap();
        assert_eq!(load(&db).unwrap()[0].title, before[0].title);
        let safety = snapshots(&db)
            .unwrap()
            .into_iter()
            .find(|p| p.to_string_lossy().ends_with("before restore.db"))
            .unwrap();
        restore(&db, &safety).unwrap();
        drop(db);
        let db = open(dir.path(), false, today).unwrap();
        assert_eq!(load(&db).unwrap()[0].title, "Modified");
        assert_eq!(load(&db).unwrap()[0].notes, "Edited");
    }
    #[test]
    fn notes_export_and_restore_across_pre_note_snapshots() {
        use crate::domain::{Horizon, Placement};
        let dir = tempfile::tempdir().unwrap();
        let today = Local::now().date_naive();
        let db = open(dir.path(), false, today).unwrap();
        let before = snapshot(&db, "manual").unwrap();
        let place = Placement::new(Horizon::Month, today).period_start();
        let change = Change::PeriodNote(place, String::new(), "=Test".into());
        commit(&db, change.clone()).unwrap();
        let after = snapshot(&db, "manual").unwrap();
        let files = export(&db).unwrap();
        for (file, expected) in [
            ("Tasks.md", "=Test"),
            ("Period notes.csv", "'=Test"),
            ("Period notes.json", "=Test"),
        ] {
            assert!(
                fs::read_to_string(files.join(file))
                    .unwrap()
                    .contains(expected)
            );
        }
        restore(&db, &before).unwrap();
        assert!(crate::store::load_period_notes(&db).unwrap().is_empty());
        commit(&db, change).unwrap();
        restore(&db, &after).unwrap();
        assert_eq!(
            crate::store::load_period_notes(&db).unwrap()[&place],
            "=Test"
        );
    }

    #[test]
    fn daily_is_idempotent_and_rotates_only_automatic_copies() {
        let dir = tempfile::tempdir().unwrap();
        let db = open(dir.path(), false, Local::now().date_naive()).unwrap();
        set(&db, "daily", "off").unwrap();
        daily(&db).unwrap();
        assert!(snapshots(&db).unwrap().is_empty());
        let manual = snapshot(&db, "manual").unwrap();
        for n in 1..=8 {
            fs::copy(
                &manual,
                manual.with_file_name(format!("2000-01-{n:02} 00-00-00.000000 daily.db")),
            )
            .unwrap();
        }
        set(&db, "daily", "on").unwrap();
        daily(&db).unwrap();
        let files = snapshots(&db).unwrap();
        assert_eq!(files.len(), 8);
        assert!(files.contains(&manual));
        daily(&db).unwrap();
        assert_eq!(files, snapshots(&db).unwrap());
    }

    #[test]
    fn exports_preserve_task_text_and_escape_csv() {
        let dir = tempfile::tempdir().unwrap();
        let db = open(dir.path(), true, Local::now().date_naive()).unwrap();
        let id = load(&db).unwrap()[0].id;
        commit(
            &db,
            Change::Details(id, "=SUM(2,3)".into(), "a\n\"b\"".into(), "work".into()),
        )
        .unwrap();
        let files = export(&db).unwrap();
        let table = fs::read_to_string(files.join("Tasks.csv")).unwrap();
        assert!(table.contains("'=SUM(2,3)"));
        assert!(table.contains("a\n\"\"b\"\""));
        let json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(files.join("Tasks.json")).unwrap()).unwrap();
        let exported_id = id.to_string();
        let task = json
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == exported_id)
            .unwrap();
        assert_eq!(task["title"], "=SUM(2,3)");
        assert_eq!(task["notes"], "a\n\"b\"");
        assert!(
            fs::read_to_string(files.join("Tasks.md"))
                .unwrap()
                .contains("=SUM(2,3)")
        );
    }
}
