//! Work out the planner that a set of fields describes.
//!
//! Copies with the same fields must reach the same result, so this may depend
//! only on the fields: never on local rows, the clock or the order of arrival.
use super::{
    Error, Result,
    capture::Fields,
    register::{Book, Kind, Record, Register, default},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Separates texts that were written apart, newest first.
const DIVIDER: &str = "\n\n---\n\n**Also edited on another device**\n\n";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct When {
    pub lane: i64,
    pub period: Option<String>,
    pub cadence: i64,
    pub anchor: Option<i64>,
    pub starts: Option<i64>,
    pub ends: Option<i64>,
    pub extra_days: i64,
}

/// `None` marks an entity that was removed.
pub(super) struct View {
    pub tasks: BTreeMap<i64, Option<Fields>>,
    pub boards: BTreeMap<i64, Option<Fields>>,
    pub periods: BTreeMap<String, Fields>,
    /// Every remaining task, including those in Trash.
    pub order: Vec<i64>,
}

pub(super) fn get<T: DeserializeOwned>(fields: &Fields, name: &str) -> Result<T> {
    let value = fields.get(name).cloned().unwrap_or_else(|| default(name));
    serde_json::from_value(value).map_err(|_| Error::Invalid(name.to_owned()))
}

/// What a field displays before any repair.
fn plain(field: &str, register: &Register) -> Value {
    if register.versions.len() < 2 {
        return register.value().cloned().unwrap_or_else(|| default(field));
    }
    let mut texts: Vec<&str> = Vec::new();
    for text in register.versions.iter().filter_map(|v| v.value.as_str()) {
        if !text.trim().is_empty() && !texts.contains(&text) {
            texts.push(text);
        }
    }
    json!(texts.join(DIVIDER))
}

/// When someone last worked on a task or board. Fields that Bearing also
/// changes by itself do not count.
pub(super) fn worked_on(record: &Record) -> Option<i64> {
    record
        .iter()
        .filter(|(field, _)| {
            !matches!(
                field.as_str(),
                "gone" | "removed" | "order" | "links" | "parent" | "board" | "previous"
            )
        })
        .filter_map(|(_, register)| register.at())
        .max()
}

/// Removing something loses to a later edit elsewhere, so that work is kept.
fn lasts(removal: &Register, record: &Record) -> bool {
    removal.value() == Some(&json!(true)) && removal.at() >= worked_on(record)
}

fn gone(record: &Record) -> bool {
    let named = record.contains_key("title") || record.contains_key("name");
    let Some(gone) = record.get("gone") else {
        return !named;
    };
    !named || lasts(gone, record)
}

fn at(book: &Book, kind: Kind, id: i64, field: &str) -> i64 {
    book.entities
        .get(&(kind, id.to_string()))
        .and_then(|record| record.get(field)?.at())
        .unwrap_or(0)
}

pub(super) fn derive(book: &Book) -> Result<View> {
    let mut view = View {
        tasks: BTreeMap::new(),
        boards: BTreeMap::new(),
        periods: BTreeMap::new(),
        order: Vec::new(),
    };
    for ((kind, id), record) in &book.entities {
        let fields = || -> Fields {
            record
                .iter()
                .map(|(field, register)| (field.clone(), plain(field, register)))
                .collect()
        };
        if *kind == Kind::Period {
            view.periods.insert(id.clone(), fields());
            continue;
        }
        let number = id
            .parse()
            .map_err(|_| Error::Invalid("identifier".into()))?;
        let fields = (!gone(record)).then(|| {
            let mut fields = fields();
            if let Some(gone) = fields.get_mut("gone") {
                *gone = json!(false);
            }
            // The same for a task in Trash.
            if let Some(register) = record.get("removed")
                && register.value() == Some(&json!(true))
            {
                fields.insert("removed".into(), json!(lasts(register, record)));
            }
            fields
        });
        if *kind == Kind::Task {
            view.tasks.insert(number, fields);
        } else {
            view.boards.insert(number, fields);
        }
    }
    name_boards(book, &mut view)?;
    for fields in view.boards.values_mut().flatten() {
        repair_columns(fields)?;
    }
    repair_tasks(book, &mut view)?;
    let mut order = Vec::new();
    for (id, fields) in &view.tasks {
        if let Some(fields) = fields {
            let key: Option<String> = get(fields, "order")?;
            order.push((key.unwrap_or_default(), *id));
        }
    }
    order.sort_unstable();
    view.order = order.into_iter().map(|(_, id)| id).collect();
    Ok(view)
}

/// Board names are unique. The board that took a name first keeps it.
fn name_boards(book: &Book, view: &mut View) -> Result<()> {
    let mut named = Vec::new();
    for (id, fields) in &view.boards {
        if let Some(fields) = fields
            && let Some(name) = get::<Option<String>>(fields, "name")?
        {
            named.push((at(book, Kind::Board, *id, "name"), *id, name));
        }
    }
    named.sort_unstable();
    // Do not hand out a name that another board chose for itself.
    let mut taken: HashSet<String> = named
        .iter()
        .map(|(_, _, name)| name.to_ascii_lowercase())
        .collect();
    let mut used = HashSet::new();
    for (_, id, name) in named {
        if used.insert(name.to_ascii_lowercase()) {
            continue;
        }
        let free = (2..)
            .map(|n| format!("{name} ({n})"))
            .find(|name| taken.insert(name.to_ascii_lowercase()));
        if let (Some(Some(fields)), Some(free)) = (view.boards.get_mut(&id), free) {
            fields.insert("name".into(), json!(free));
        }
    }
    Ok(())
}

/// A board has at least one column, and its order lists each column once.
fn repair_columns(fields: &mut Fields) -> Result<()> {
    let mut known = BTreeSet::new();
    for field in fields.keys() {
        if let Some(id) = field
            .strip_prefix("col.")
            .and_then(|f| f.strip_suffix(".name"))
        {
            let id: i64 = id.parse().map_err(|_| Error::Invalid("column".into()))?;
            known.insert(id);
        }
    }
    let mut open = BTreeSet::new();
    for id in &known {
        if !get::<bool>(fields, &format!("col.{id}.gone"))? {
            open.insert(*id);
        }
    }
    let mut order: Vec<i64> = get(fields, "column_order")?;
    if open.is_empty() {
        // Two copies each removed the columns that the other kept. The later
        // layout wins.
        let id = order.iter().copied().find(|id| known.contains(id));
        let id = id.or(known.first().copied()).unwrap_or(0);
        fields
            .entry(format!("col.{id}.name"))
            .or_insert_with(|| json!("To do"));
        fields.insert(format!("col.{id}.gone"), json!(false));
        open.insert(id);
    }
    let mut seen = HashSet::new();
    order.retain(|id| open.contains(id) && seen.insert(*id));
    order.extend(open.iter().filter(|id| !seen.contains(*id)));
    fields.insert("column_order".into(), json!(order));
    Ok(())
}

fn repair_tasks(book: &Book, view: &mut View) -> Result<()> {
    let mut columns = HashMap::<i64, Vec<i64>>::new();
    for (id, fields) in &view.boards {
        if let Some(fields) = fields {
            columns.insert(*id, get(fields, "column_order")?);
        }
    }
    let mut present = HashSet::new();
    let mut kept = HashSet::new();
    for (id, fields) in &view.tasks {
        if let Some(fields) = fields {
            present.insert(*id);
            if !get::<bool>(fields, "removed")? {
                kept.insert(*id);
            }
        }
    }
    let mut parents = Vec::new();
    let mut occurrences = HashSet::new();
    for (id, fields) in &mut view.tasks {
        let Some(fields) = fields else { continue };
        if let Some((board, column)) = get::<Option<(i64, Option<i64>)>>(fields, "board")? {
            let value = match columns.get(&board) {
                // Bearing gives a trashed task a valid column when it is restored.
                Some(open) if column.is_some_and(|c| open.contains(&c)) || !kept.contains(id) => {
                    json!([board, column])
                }
                Some(open) => json!([board, open[0]]),
                None => Value::Null,
            };
            fields.insert("board".into(), value);
        }
        // A repeating task has one next occurrence.
        if let Some(previous) = get::<Option<i64>>(fields, "previous")?
            && (!present.contains(&previous) || !occurrences.insert(previous))
        {
            fields.insert("previous".into(), Value::Null);
        }
        let links: Vec<i64> = get(fields, "links")?;
        if links.iter().any(|child| !present.contains(child)) {
            let links: Vec<_> = links.into_iter().filter(|c| present.contains(c)).collect();
            fields.insert("links".into(), json!(links));
        }
        if let Some(parent) = get::<Option<i64>>(fields, "parent")? {
            if kept.contains(&parent) {
                parents.push((at(book, Kind::Task, *id, "parent"), *id, parent));
            }
            fields.insert("parent".into(), Value::Null);
        }
    }
    // Add links from the newest. One that would close a loop is left out, so
    // the older half of two conflicting moves gives way.
    parents.sort_unstable_by(|a, b| b.cmp(a));
    let mut links = HashMap::new();
    for (_, id, parent) in parents {
        let mut above = Some(parent);
        while let Some(task) = above
            && task != id
        {
            above = links.get(&task).copied();
        }
        if above.is_none() {
            links.insert(id, parent);
            if let Some(Some(fields)) = view.tasks.get_mut(&id) {
                fields.insert("parent".into(), json!(parent));
            }
        }
    }
    Ok(())
}

impl View {
    pub fn entity(&self, kind: Kind, id: &str) -> Option<&Fields> {
        match kind {
            Kind::Period => self.periods.get(id),
            Kind::Task => self.tasks.get(&id.parse().ok()?)?.as_ref(),
            Kind::Board => self.boards.get(&id.parse().ok()?)?.as_ref(),
        }
    }

    /// Remember what each field displays, to recognise later local edits.
    pub fn mark_shown(&self, book: &mut Book) {
        for ((kind, id), record) in &mut book.entities {
            let fields = self.entity(*kind, id);
            for (field, register) in record {
                match fields {
                    Some(fields) => {
                        if let Some(value) = fields.get(field) {
                            register.show(value.clone());
                        }
                    }
                    None if field == "gone" => register.show(json!(true)),
                    None => {}
                }
            }
        }
    }
}
