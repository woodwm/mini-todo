//! Turn rows edited on this copy into recorded edits.
use super::{
    Result, order,
    register::{Book, Entity, Kind, Record, default},
    view::worked_on,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub(super) type Fields = BTreeMap<String, Value>;

pub(super) fn pending(c: &Connection) -> Result<bool> {
    Ok(c.prepare("SELECT 1 FROM sync_dirty")?.exists([])?)
}

/// Record the rows that the triggers marked, at the time of their last edit.
pub(super) fn edits(c: &Connection, book: &mut Book) -> Result<()> {
    let mut dirty = HashMap::<Entity, HashMap<String, i64>>::new();
    let mut query = c.prepare("SELECT kind,entity,field,at FROM sync_dirty")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let kind = Kind::parse(&row.get::<_, String>(0)?)?;
        dirty
            .entry((kind, row.get(1)?))
            .or_default()
            .insert(row.get(2)?, row.get(3)?);
    }
    let mut moved = HashMap::new();
    for (entity, fields) in &dirty {
        record(c, book, entity, |field| fields.get(field).copied())?;
        if let (Kind::Task, Some(at)) = (entity.0, fields.get("order")) {
            moved.insert(entity.1.clone(), *at);
        }
    }
    if let Some(latest) = moved.values().max().copied() {
        reorder(c, book, |id| moved.get(id).copied().unwrap_or(latest))?;
    }
    c.execute("DELETE FROM sync_dirty", [])?;
    Ok(())
}

/// Record everything that differs from the fields, as edits made at `at`.
pub(super) fn all(c: &Connection, book: &mut Book, at: i64) -> Result<()> {
    let mut entities: BTreeSet<Entity> = book.entities.keys().cloned().collect();
    for (kind, sql) in [
        (Kind::Task, "SELECT CAST(item AS TEXT) FROM placements"),
        (Kind::Board, "SELECT CAST(id AS TEXT) FROM projects"),
        (Kind::Period, "SELECT lane||'/'||start FROM period_notes"),
    ] {
        for id in c.prepare(sql)?.query_map([], |r| r.get(0))? {
            entities.insert((kind, id?));
        }
    }
    for entity in &entities {
        record(c, book, entity, |_| Some(at))?;
    }
    reorder(c, book, |_| at)?;
    c.execute("DELETE FROM sync_dirty", [])?;
    Ok(())
}

/// The trigger's name for a field. A board's columns are marked together.
fn mark(field: &str) -> &str {
    if field.starts_with("col.") || field == "column_order" {
        "columns"
    } else {
        field
    }
}

fn record(
    c: &Connection,
    book: &mut Book,
    entity: &Entity,
    edited: impl Fn(&str) -> Option<i64>,
) -> Result<()> {
    let current = read(c, entity.0, &entity.1)?;
    let device = book.device.clone();
    let record = book.entities.entry(entity.clone()).or_default();
    let shown_gone = record
        .get("gone")
        .is_some_and(|r| r.shown == Some(json!(true)));
    let Some(mut current) = current else {
        // Created and removed again before it was ever recorded.
        if record.is_empty() {
            book.entities.remove(entity);
        } else if !shown_gone && let Some(at) = edited("gone") {
            edit(record, "gone", json!(true), at, &device);
        }
        return Ok(());
    };
    if shown_gone && let Some(at) = edited("title").or_else(|| edited("name")) {
        edit(record, "gone", json!(false), at, &device);
    }
    // A removed column keeps its last name, so that a repair can bring it back.
    for field in record.keys() {
        if let Some(column) = field.strip_suffix(".name")
            && !current.contains_key(field)
        {
            current.insert(format!("{column}.gone"), json!(true));
        } else if !field.starts_with("col.") && !matches!(field.as_str(), "order" | "gone") {
            current
                .entry(field.clone())
                .or_insert_with(|| default(field));
        }
    }
    let trashed = current.get("removed") == Some(&json!(true));
    let removed = current.remove_entry("removed");
    // The last one, so that it can come after everything this copy knows, even
    // an edit from a device whose clock is ahead. Otherwise it would not last.
    for (field, value) in current.into_iter().chain(removed) {
        let Some(mut at) = edited(mark(&field)) else {
            continue;
        };
        if field == "removed" && trashed {
            at = at.max(worked_on(record).unwrap_or(at));
        }
        let same = match record.get(&field) {
            Some(known) => known.shown.as_ref() == Some(&value) && !shown_gone,
            // Every task and board has a name, so one always has a record.
            None => value == default(&field) && !matches!(field.as_str(), "title" | "name"),
        };
        if !same {
            edit(record, &field, value, at, &device);
        }
    }
    Ok(())
}

fn edit(record: &mut Record, field: &str, value: Value, at: i64, device: &str) {
    record
        .entry(field.to_owned())
        .or_default()
        .edit(field, value, at, device);
}

fn reorder(c: &Connection, book: &mut Book, at: impl Fn(&str) -> i64) -> Result<()> {
    let ids: Vec<i64> = c
        .prepare("SELECT id FROM todos JOIN placements ON item=id ORDER BY sort_order,id")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let keyed: Vec<_> = ids
        .into_iter()
        .map(|id| {
            let key = book
                .entities
                .get(&(Kind::Task, id.to_string()))
                .and_then(|record| record.get("order")?.value()?.as_str().map(str::to_owned));
            (id, key)
        })
        .collect();
    let device = book.device.clone();
    for (id, key) in order::rekey(&keyed) {
        let id = id.to_string();
        let at = at(&id);
        let record = book.entities.entry((Kind::Task, id)).or_default();
        edit(record, "order", json!(key), at, &device);
    }
    Ok(())
}

/// The current fields of an entity, except its order. `None` if it has no row.
fn read(c: &Connection, kind: Kind, id: &str) -> Result<Option<Fields>> {
    let fields = match kind {
        Kind::Task => task(c, id)?,
        Kind::Board => board(c, id)?,
        Kind::Period => {
            let note: Option<String> = c
                .prepare_cached("SELECT note FROM period_notes WHERE lane||'/'||start=?1")?
                .query_row([id], |r| r.get(0))
                .optional()?;
            Some(vec![("note", json!(note.unwrap_or_default()))])
        }
    };
    let Some(fields) = fields else {
        return Ok(None);
    };
    let mut result = columns(c, kind, id)?;
    result.extend(fields.into_iter().map(|(name, value)| (name.into(), value)));
    Ok(Some(result))
}

type Named = Vec<(&'static str, Value)>;

fn task(c: &Connection, id: &str) -> Result<Option<Named>> {
    let links: Vec<i64> = c
        .prepare_cached(
            "SELECT child FROM deleted_links WHERE owner=CAST(?1 AS INTEGER) ORDER BY child",
        )?
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(c.prepare_cached(
        "SELECT title,completed,(SELECT day FROM completion_days WHERE task=id),
            lane,period,cadence,anchor,starts,ends,
            coalesce((SELECT extra_days FROM task_spans WHERE task=id),0),
            parent,project,board_column,removed,deadline,notes,tags,previous,
            EXISTS(SELECT 1 FROM priorities WHERE item=id)
         FROM todos JOIN placements ON item=id WHERE id=CAST(?1 AS INTEGER)",
    )?
    .query_row([id], |r| {
        let int = |i| r.get::<_, Option<i64>>(i);
        let text = |i| r.get::<_, Option<String>>(i);
        Ok(vec![
            ("title", json!(text(0)?)),
            ("done", json!([r.get::<_, bool>(1)?, text(2)?])),
            (
                "when",
                json!({
                    "lane": int(3)?, "period": text(4)?, "cadence": int(5)?, "anchor": int(6)?,
                    "starts": int(7)?, "ends": int(8)?, "extra_days": int(9)?,
                }),
            ),
            ("parent", json!(int(10)?)),
            (
                "board",
                match int(11)? {
                    Some(board) => json!([board, int(12)?]),
                    None => Value::Null,
                },
            ),
            ("removed", json!(r.get::<_, bool>(13)?)),
            ("deadline", json!(text(14)?)),
            ("notes", json!(text(15)?)),
            ("tags", json!(text(16)?)),
            ("previous", json!(int(17)?)),
            ("priority", json!(r.get::<_, bool>(18)?)),
            ("links", json!(links)),
        ])
    })
    .optional()?)
}

fn board(c: &Connection, id: &str) -> Result<Option<Named>> {
    let steps: Vec<Value> = c
        .prepare_cached(
            "SELECT title,lane,parent,board_column FROM template_steps
             WHERE project=CAST(?1 AS INTEGER) ORDER BY position",
        )?
        .query_map([id], |r| {
            Ok(json!([
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, i64>(3)?
            ]))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(c.prepare_cached(
        "SELECT name,style,favourite,archived FROM projects WHERE id=CAST(?1 AS INTEGER)",
    )?
    .query_row([id], |r| {
        Ok(vec![
            ("name", json!(r.get::<_, Option<String>>(0)?)),
            ("style", json!(r.get::<_, i64>(1)?)),
            ("favourite", json!(r.get::<_, bool>(2)?)),
            ("archived", json!(r.get::<_, bool>(3)?)),
            ("steps", json!(steps)),
        ])
    })
    .optional()?)
}

/// Each column has its own fields, so renaming one and recolouring another
/// both survive.
fn columns(c: &Connection, kind: Kind, id: &str) -> Result<Fields> {
    let mut fields = Fields::new();
    if kind != Kind::Board {
        return Ok(fields);
    }
    let mut query = c.prepare_cached(
        "SELECT col,name,color,collapsed FROM board_columns
         WHERE project=CAST(?1 AS INTEGER) ORDER BY position",
    )?;
    let mut rows = query.query(params![id])?;
    let mut ids = Vec::new();
    while let Some(row) = rows.next()? {
        let column: i64 = row.get(0)?;
        ids.push(column);
        fields.insert(
            format!("col.{column}.name"),
            json!(row.get::<_, String>(1)?),
        );
        fields.insert(format!("col.{column}.color"), json!(row.get::<_, i64>(2)?));
        fields.insert(
            format!("col.{column}.collapsed"),
            json!(row.get::<_, bool>(3)?),
        );
        fields.insert(format!("col.{column}.gone"), json!(false));
    }
    fields.insert("column_order".into(), json!(ids));
    Ok(fields)
}
