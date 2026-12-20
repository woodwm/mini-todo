//! Revision tracking belongs to the database so desktop edits, autosaves, undo,
//! and service writes participate in the same transaction. Revisions are opaque
//! change markers: one command can advance the workspace counter several times.
use rusqlite::{Connection, Error, Result};

pub(crate) fn generation(c: &Connection) -> Result<String> {
    c.query_row(
        "SELECT generation FROM workspace_metadata WHERE id=1",
        [],
        |r| r.get(0),
    )
}

pub(crate) fn counter(c: &Connection) -> Result<i64> {
    c.query_row(
        "SELECT counter FROM workspace_metadata WHERE id=1",
        [],
        |r| r.get(0),
    )
}

pub(crate) fn task(c: &Connection, id: i64) -> Result<i64> {
    c.query_row(
        "SELECT revision FROM task_revisions WHERE task_id=?1",
        [id],
        |r| r.get(0),
    )
}

pub(crate) fn project(c: &Connection, id: i64) -> Result<i64> {
    c.query_row(
        "SELECT revision FROM project_revisions WHERE project_id=?1",
        [id],
        |r| r.get(0),
    )
}

pub(crate) fn rotate(c: &Connection) -> Result<()> {
    if c.execute(
        "UPDATE workspace_metadata SET generation=lower(hex(randomblob(16))) WHERE id=1",
        [],
    )? != 1
    {
        return Err(Error::InvalidQuery);
    }
    c.execute("DELETE FROM mutation_receipts", [])?;
    Ok(())
}

pub(super) fn initialize(c: &Connection) -> Result<()> {
    // Older profiles create these auxiliary tables lazily. Install all three
    // before registering the triggers. Tombstones intentionally have no FKs.
    c.execute_batch("
        CREATE TABLE IF NOT EXISTS completion_days(task INTEGER PRIMARY KEY REFERENCES todos(id) ON DELETE CASCADE, day TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS task_spans(task INTEGER PRIMARY KEY REFERENCES placements(item) ON DELETE CASCADE, extra_days INTEGER NOT NULL CHECK(extra_days>0));
        CREATE TABLE IF NOT EXISTS period_notes(lane INTEGER NOT NULL CHECK(lane IN (1,2)), start TEXT NOT NULL, note TEXT NOT NULL, PRIMARY KEY(lane,start));
        CREATE TABLE workspace_metadata(
            id INTEGER PRIMARY KEY CHECK(id=1),
            generation TEXT NOT NULL,
            counter INTEGER NOT NULL CHECK(typeof(counter)='integer' AND counter>0));
        INSERT INTO workspace_metadata VALUES(1,lower(hex(randomblob(16))),1);
        CREATE TABLE task_revisions(task_id INTEGER PRIMARY KEY, revision INTEGER NOT NULL);
        CREATE TABLE project_revisions(project_id INTEGER PRIMARY KEY, revision INTEGER NOT NULL);
        INSERT INTO task_revisions SELECT item,1 FROM placements;
        INSERT INTO project_revisions SELECT id,1 FROM projects;
        CREATE TABLE mutation_receipts(
            workspace TEXT NOT NULL,actor TEXT NOT NULL,request_id TEXT NOT NULL,
            digest BLOB NOT NULL,generation TEXT NOT NULL,change_id TEXT NOT NULL,
            metadata TEXT NOT NULL,expires INTEGER NOT NULL,undone INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(workspace,actor,request_id));
    ")?;
    for (_, sql) in triggers() {
        c.execute_batch(&sql)?;
    }
    Ok(())
}

// Generate all three event variants from the same list of material columns.
// Only constants from this module enter SQL. No-op UPDATEs leave tokens stable.
fn triggers() -> Vec<(String, String)> {
    let mut result = Vec::new();
    for (table, fields) in [
        ("todos", "id title completed sort_order"),
        (
            "placements",
            "item lane period parent project removed cadence anchor starts ends previous board_column deadline notes tags",
        ),
        ("priorities", "item"),
        ("completion_days", "task day"),
        ("task_spans", "task extra_days"),
        ("projects", "id name style favourite archived"),
        ("board_columns", "project col position name color collapsed"),
        (
            "template_steps",
            "project position title lane parent board_column",
        ),
        ("period_notes", "lane start note"),
    ] {
        for event in ["insert", "update", "delete"] {
            let name = format!("hz_revision_{table}_{event}");
            let mut sql = format!("CREATE TRIGGER {name} AFTER {event} ON {table}");
            let changed = |fields: &str| {
                fields
                    .split_whitespace()
                    .map(|f| format!("OLD.{f} IS NOT NEW.{f} COLLATE BINARY"))
                    .collect::<Vec<_>>()
                    .join(" OR ")
            };
            if event == "update" {
                sql.push_str(&format!(" WHEN {}", changed(fields)));
            }
            sql.push_str(" BEGIN UPDATE workspace_metadata SET counter=counter+1 WHERE id=1;");
            let mut touch = |kind: &str, id: &str, relevant: &str| {
                let condition = if event == "update" && !relevant.is_empty() {
                    format!(" AND ({})", changed(relevant))
                } else {
                    String::new()
                };
                sql.push_str(&format!(" INSERT INTO {kind}_revisions({kind}_id,revision)
                    SELECT {id},counter FROM workspace_metadata WHERE id=1 AND ({id}) IS NOT NULL{condition}
                    ON CONFLICT({kind}_id) DO UPDATE SET revision=excluded.revision;"));
            };
            for row in match event {
                "insert" => &["NEW"][..],
                "delete" => &["OLD"][..],
                _ => &["OLD", "NEW"][..],
            } {
                match table {
                    "todos" => {
                        touch("task", &format!("{row}.id"), "");
                        for (kind, field) in [("task", "parent"), ("project", "project")] {
                            touch(
                                kind,
                                &format!(
                                    "(SELECT {field} FROM placements WHERE item={row}.id AND removed=0)"
                                ),
                                "completed",
                            );
                        }
                    }
                    "placements" => {
                        touch("task", &format!("{row}.item"), "");
                        touch("task", &format!("{row}.parent"), "parent removed");
                        touch("task", &format!("{row}.previous"), "previous removed");
                        touch(
                            "project",
                            &format!("{row}.project"),
                            "project board_column removed",
                        );
                    }
                    "priorities" => touch("task", &format!("{row}.item"), ""),
                    "completion_days" | "task_spans" => touch("task", &format!("{row}.task"), ""),
                    "projects" => touch("project", &format!("{row}.id"), ""),
                    "board_columns" | "template_steps" => {
                        touch("project", &format!("{row}.project"), "")
                    }
                    "period_notes" => {}
                    _ => unreachable!(),
                }
            }
            sql.push_str(" END");
            result.push((name, sql));
        }
    }
    result
}

pub(crate) fn validate(c: &Connection) -> Result<()> {
    let token = generation(c)?;
    if token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) || counter(c)? < 1 {
        return Err(Error::InvalidQuery);
    }
    c.prepare("SELECT workspace,actor,request_id,digest,generation,change_id,metadata,expires,undone FROM mutation_receipts")?;
    let key = c.query_row("SELECT group_concat(name, ',') FROM (SELECT name FROM pragma_table_info('mutation_receipts') WHERE pk>0 ORDER BY pk)", [], |r|r.get::<_,String>(0))?;
    if key != "workspace,actor,request_id" {
        return Err(Error::InvalidQuery);
    }
    let mut trigger =
        c.prepare("SELECT 1 FROM sqlite_schema WHERE type='trigger' AND name=?1 AND sql=?2")?;
    for (name, sql) in triggers() {
        if !trigger.exists((name, sql))? {
            return Err(Error::InvalidQuery);
        }
    }
    if c.prepare("SELECT 1 FROM placements LEFT JOIN task_revisions ON item=task_id WHERE task_id IS NULL
        UNION ALL SELECT 1 FROM projects LEFT JOIN project_revisions ON id=project_id WHERE project_id IS NULL
        UNION ALL SELECT 1 FROM task_revisions WHERE revision NOT BETWEEN 1 AND ?1
        UNION ALL SELECT 1 FROM project_revisions WHERE revision NOT BETWEEN 1 AND ?1")?.exists([counter(c)?])? {
        return Err(Error::InvalidQuery);
    }
    Ok(())
}
