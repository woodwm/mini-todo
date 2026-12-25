//! Tables and triggers of a synced profile. They sit beside the versioned
//! schema, so profiles without sync are unchanged.
use rusqlite::{Connection, Result};
use sha2::{Digest, Sha256};

pub(super) fn installed(c: &Connection) -> Result<bool> {
    c.prepare_cached("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='sync_state'")?
        .exists([])
}

pub(super) fn install(c: &Connection) -> Result<()> {
    c.execute_batch(
        "CREATE TABLE sync_state(
            id INTEGER PRIMARY KEY CHECK(id=1),
            device TEXT NOT NULL,
            copy TEXT NOT NULL,
            generation TEXT NOT NULL,
            seq INTEGER NOT NULL DEFAULT 0,
            applying INTEGER NOT NULL DEFAULT 0,
            keep_backup INTEGER NOT NULL DEFAULT 0,
            stale INTEGER NOT NULL DEFAULT 0,
            token TEXT,
            server TEXT,
            clock INTEGER);
         INSERT INTO sync_state(id,device,copy,generation)
            SELECT 1,lower(hex(randomblob(8))),lower(hex(randomblob(16))),generation
            FROM workspace_metadata WHERE id=1;
         CREATE TABLE sync_dirty(
            kind TEXT NOT NULL, entity TEXT NOT NULL, field TEXT NOT NULL, at INTEGER NOT NULL,
            PRIMARY KEY(kind,entity,field)) WITHOUT ROWID;
         CREATE TABLE sync_fields(
            kind TEXT NOT NULL, entity TEXT NOT NULL, field TEXT NOT NULL,
            versions TEXT NOT NULL, shown TEXT, seq INTEGER NOT NULL, source TEXT,
            PRIMARY KEY(kind,entity,field));
         CREATE INDEX sync_fields_seq ON sync_fields(seq);
         CREATE TABLE sync_peers(copy TEXT PRIMARY KEY, seq INTEGER NOT NULL);
         CREATE TABLE sync_tokens(copy TEXT PRIMARY KEY, token TEXT NOT NULL);",
    )?;
    for sql in triggers() {
        c.execute_batch(&sql)?;
    }
    Ok(())
}

pub(super) fn uninstall(c: &Connection) -> Result<()> {
    let triggers: Vec<String> = c
        .prepare("SELECT name FROM sqlite_schema WHERE type='trigger' AND name GLOB 'hz_sync_*'")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_>>()?;
    for name in triggers {
        c.execute_batch(&format!("DROP TRIGGER {name}"))?;
    }
    c.execute_batch(
        "DROP TABLE IF EXISTS sync_tokens; DROP TABLE IF EXISTS sync_peers;
         DROP TABLE IF EXISTS sync_fields; DROP TABLE IF EXISTS sync_dirty;
         DROP TABLE IF EXISTS sync_state;",
    )
}

/// Milliseconds since 1970. Tests set `clock` to simulate slow and fast devices.
const NOW: &str =
    "coalesce((SELECT clock FROM sync_state),CAST(unixepoch('subsec')*1000 AS INTEGER))";

pub(super) fn now(c: &Connection) -> Result<i64> {
    c.query_row(&format!("SELECT {NOW}"), [], |r| r.get(0))
}

/// `(columns, field)`: an update to any of the columns edits the field.
type Fields = &'static [(&'static str, &'static str)];

fn triggers() -> Vec<String> {
    // Deleting the row of a task or board removes the whole entity. Every other
    // table holds a part of one, so any write there edits that part.
    let tables: [(&str, &str, &str, Fields, bool); 9] = [
        (
            "todos",
            "task",
            "id",
            &[
                ("title", "title"),
                ("completed", "done"),
                ("sort_order", "order"),
            ],
            true,
        ),
        (
            "placements",
            "task",
            "item",
            &[
                ("lane period cadence anchor starts ends", "when"),
                ("parent", "parent"),
                ("project board_column", "board"),
                ("removed", "removed"),
                ("deadline", "deadline"),
                ("notes", "notes"),
                ("tags", "tags"),
                ("previous", "previous"),
            ],
            true,
        ),
        ("priorities", "task", "item", &[("item", "priority")], false),
        ("completion_days", "task", "task", &[("day", "done")], false),
        (
            "task_spans",
            "task",
            "task",
            &[("extra_days", "when")],
            false,
        ),
        (
            "deleted_links",
            "task",
            "owner",
            &[("child", "links")],
            false,
        ),
        (
            "projects",
            "board",
            "id",
            &[
                ("name", "name"),
                ("style", "style"),
                ("favourite", "favourite"),
                ("archived", "archived"),
            ],
            true,
        ),
        (
            "board_columns",
            "board",
            "project",
            &[("position name color collapsed", "columns")],
            false,
        ),
        (
            "template_steps",
            "board",
            "project",
            &[("position title lane parent board_column", "steps")],
            false,
        ),
    ];
    let mut result = Vec::new();
    let mut add = |table: &str, event: &str, field: &str, condition: &str, body: String| {
        result.push(format!(
            "CREATE TRIGGER hz_sync_{table}_{event}_{field} AFTER {event} ON {table}
             WHEN (SELECT applying FROM sync_state)=0{condition} BEGIN {body} END"
        ));
    };
    let mark = |kind: &str, entity: &str, field: &str| {
        format!(
            "INSERT INTO sync_dirty VALUES('{kind}',{entity},'{field}',{NOW})
             ON CONFLICT DO UPDATE SET at=excluded.at;"
        )
    };
    for (table, kind, id, fields, owns_entity) in tables {
        for (columns, field) in fields {
            let changed = columns
                .split(' ')
                .map(|c| format!("OLD.{c} IS NOT NEW.{c} COLLATE BINARY"))
                .collect::<Vec<_>>()
                .join(" OR ");
            let new = format!("CAST(NEW.{id} AS TEXT)");
            add(table, "insert", field, "", mark(kind, &new, field));
            add(
                table,
                "update",
                field,
                &format!(" AND ({changed})"),
                mark(kind, &new, field),
            );
            if !owns_entity {
                let old = format!("CAST(OLD.{id} AS TEXT)");
                add(table, "delete", field, "", mark(kind, &old, field));
            }
        }
        if owns_entity {
            let old = format!("CAST(OLD.{id} AS TEXT)");
            add(table, "delete", "gone", "", mark(kind, &old, "gone"));
        }
    }
    for (event, row) in [("insert", "NEW"), ("update", "NEW"), ("delete", "OLD")] {
        let entity = format!("{row}.lane||'/'||{row}.start");
        add(
            "period_notes",
            event,
            "note",
            "",
            mark("period", &entity, "note"),
        );
    }
    result
}

/// Two copies that complete the same repeating task must create the same next
/// occurrence. `None` keeps the usual random ID when the profile is not synced.
pub(crate) fn occurrence_id(c: &Connection, previous: i64) -> Result<Option<i64>> {
    use mini_todo_core::ids::{FALLBACK_MIN_ID, MAX_SAFE_ID};
    if !installed(c)? {
        return Ok(None);
    }
    let digest = Sha256::digest(format!("bearing-occurrence/{previous}"));
    let number = digest[..8]
        .iter()
        .fold(0u64, |n, byte| n << 8 | u64::from(*byte));
    let span = (MAX_SAFE_ID - FALLBACK_MIN_ID + 1) as u64;
    Ok(Some(FALLBACK_MIN_ID + (number % span) as i64))
}
