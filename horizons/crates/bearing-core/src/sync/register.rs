//! The recorded fields of every entity, and how two records of a field merge.
use super::{Error, Result};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Task,
    Board,
    Period,
}

impl Kind {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Task => "task",
            Self::Board => "board",
            Self::Period => "period",
        }
    }
    pub(super) fn parse(name: &str) -> Result<Self> {
        [Self::Task, Self::Board, Self::Period]
            .into_iter()
            .find(|kind| kind.name() == name)
            .ok_or_else(|| Error::Invalid("item".into()))
    }
}

/// One recorded value of a field.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Version {
    pub at: i64,
    pub device: String,
    pub value: Value,
    /// For texts only: the latest edit by each device that this one includes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub seen: BTreeMap<String, i64>,
}

impl Version {
    fn rank(&self) -> (i64, &str, String) {
        (self.at, &self.device, self.value.to_string())
    }
    fn includes(&self, other: &Self) -> bool {
        self.seen
            .get(&other.device)
            .is_some_and(|at| *at >= other.at)
    }
}

/// A field as it travels between copies.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub kind: Kind,
    pub entity: String,
    pub field: String,
    pub versions: Vec<Version>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Register {
    /// Newest first. Only texts edited apart have more than one.
    pub versions: Vec<Version>,
    /// The value this copy displays, after repairs.
    pub shown: Option<Value>,
    /// The copy that already has exactly these versions, because it sent them.
    source: Option<String>,
    changed: bool,
    shown_changed: bool,
}

/// These keep every concurrent version instead of the latest.
pub(super) fn is_text(field: &str) -> bool {
    matches!(field, "notes" | "note")
}

/// The value of a field without a record. Most tasks leave most fields unset.
pub(super) fn default(field: &str) -> Value {
    match field {
        "done" => json!([false, null]),
        "links" | "steps" | "column_order" => json!([]),
        "notes" | "note" | "tags" => json!(""),
        "removed" | "priority" | "favourite" | "archived" | "gone" => json!(false),
        "style" => json!(0),
        _ if field.starts_with("col.") && field.ends_with(".gone") => json!(false),
        _ => Value::Null,
    }
}

impl Register {
    pub fn at(&self) -> Option<i64> {
        self.versions.iter().map(|v| v.at).max()
    }

    pub fn value(&self) -> Option<&Value> {
        self.versions.first().map(|v| &v.value)
    }

    /// Record a local edit. It supersedes every version known to this copy.
    pub fn edit(&mut self, field: &str, value: Value, at: i64, device: &str) {
        let at = self.at().map_or(at, |last| at.max(last + 1));
        let mut seen = BTreeMap::new();
        if is_text(field) {
            for version in &self.versions {
                for (device, at) in &version.seen {
                    let last = seen.entry(device.clone()).or_insert(*at);
                    *last = (*last).max(*at);
                }
            }
            seen.insert(device.to_owned(), at);
        }
        self.versions = vec![Version {
            at,
            device: device.to_owned(),
            value: value.clone(),
            seen,
        }];
        self.changed = true;
        self.source = None;
        self.show(value);
    }

    pub fn show(&mut self, value: Value) {
        if self.shown.as_ref() != Some(&value) {
            self.shown = Some(value);
            self.shown_changed = true;
        }
    }

    fn merge(&mut self, field: &str, incoming: &[Version], from: &str) -> bool {
        let mut all = self.versions.clone();
        all.extend_from_slice(incoming);
        all.sort_by(|a, b| b.rank().cmp(&a.rank()));
        all.dedup_by(|b, a| a.at == b.at && a.device == b.device);
        let kept: Vec<_> = if is_text(field) {
            (0..all.len())
                .filter(|&i| !(0..all.len()).any(|j| i != j && all[j].includes(&all[i])))
                .map(|i| all[i].clone())
                .collect()
        } else {
            all.truncate(1);
            all
        };
        if kept == self.versions {
            return false;
        }
        self.source = (kept == incoming).then(|| from.to_owned());
        self.versions = kept;
        self.changed = true;
        true
    }
}

/// Stored in place of a displayed value that equals the recorded one, so that
/// long notes are not kept twice. It cannot be mistaken for JSON.
const SAME: &str = "=";

pub(super) type Entity = (Kind, String);
pub(super) type Record = BTreeMap<String, Register>;

/// All fields of a profile, held in memory for one transaction.
pub(super) struct Book {
    pub device: String,
    pub entities: HashMap<Entity, Record>,
}

impl Book {
    pub fn load(c: &Connection) -> Result<Self> {
        let device = c.query_row("SELECT device FROM sync_state", [], |r| r.get(0))?;
        let mut entities = HashMap::<Entity, Record>::new();
        let mut query = c.prepare("SELECT kind,entity,field,versions,shown FROM sync_fields")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let shown = row.get_ref(4)?.as_str_or_null().map_err(sql)?;
            let mut register = Register {
                versions: parse(row.get_ref(3)?.as_str().map_err(sql)?)?,
                ..Default::default()
            };
            register.shown = match shown {
                Some(SAME) => register.value().cloned(),
                shown => shown.map(parse).transpose()?,
            };
            let kind = Kind::parse(row.get_ref(0)?.as_str().map_err(sql)?)?;
            entities
                .entry((kind, row.get(1)?))
                .or_default()
                .insert(row.get(2)?, register);
        }
        Ok(Self { device, entities })
    }

    pub fn save(&self, c: &Connection) -> Result<()> {
        let mut seq: i64 = c.query_row("SELECT seq FROM sync_state", [], |r| r.get(0))?;
        let mut write = c.prepare(
            "INSERT INTO sync_fields VALUES(?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT DO UPDATE SET versions=excluded.versions,shown=excluded.shown,seq=excluded.seq,source=excluded.source",
        )?;
        let mut show =
            c.prepare("UPDATE sync_fields SET shown=?4 WHERE kind=?1 AND entity=?2 AND field=?3")?;
        for ((kind, entity), record) in &self.entities {
            for (field, register) in record {
                let shown = register.shown.as_ref().map(|shown| {
                    if register.value() == Some(shown) {
                        SAME.to_owned()
                    } else {
                        shown.to_string()
                    }
                });
                if register.changed {
                    seq += 1;
                    let versions = serde_json::to_string(&register.versions)
                        .map_err(|_| Error::Invalid(field.clone()))?;
                    write.execute((
                        kind.name(),
                        entity,
                        field,
                        versions,
                        shown,
                        seq,
                        &register.source,
                    ))?;
                } else if register.shown_changed {
                    show.execute((kind.name(), entity, field, shown))?;
                }
            }
        }
        c.execute("UPDATE sync_state SET seq=?1", [seq])?;
        Ok(())
    }

    pub fn merge(&mut self, changes: &[Change], from: &str) -> Result<bool> {
        let mut merged = false;
        for change in changes {
            if change.versions.is_empty()
                || (change.kind != Kind::Period && change.entity.parse::<i64>().is_err())
            {
                return Err(Error::Invalid(change.field.clone()));
            }
            merged |= self
                .entities
                .entry((change.kind, change.entity.clone()))
                .or_default()
                .entry(change.field.clone())
                .or_default()
                .merge(&change.field, &change.versions, from);
        }
        Ok(merged)
    }
}

/// Fields recorded after a point, except those that `to` sent itself.
pub(super) fn since(c: &Connection, after: i64, to: &str) -> Result<Vec<Change>> {
    let mut query =
        c.prepare("SELECT kind,entity,field,versions FROM sync_fields WHERE seq>?1 AND source IS NOT ?2 ORDER BY seq")?;
    let mut rows = query.query((after, to))?;
    let mut result = Vec::new();
    while let Some(row) = rows.next()? {
        result.push(Change {
            kind: Kind::parse(row.get_ref(0)?.as_str().map_err(sql)?)?,
            entity: row.get(1)?,
            field: row.get(2)?,
            versions: parse(row.get_ref(3)?.as_str().map_err(sql)?)?,
        });
    }
    Ok(result)
}

fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Result<T> {
    serde_json::from_str(text).map_err(|_| Error::Invalid("record".into()))
}

fn sql(error: rusqlite::types::FromSqlError) -> Error {
    Error::Storage(error.into())
}
