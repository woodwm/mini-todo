//! Reminder settings belong to a Bearing profile. A single preference keeps
//! delivery receipts, snoozes and rules together through backup and restore.
use crate::{Workspace, domain::Item};
use chrono::{Duration, Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const PREFERENCE: &str = "reminders.v1";
const RECOVERY: i64 = 86_400;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Reminders {
    pub enabled: bool,
    pub system: bool,
    pub sound: bool,
    pub recover: bool,
    pub default_lead: Option<u16>,
    pub deadline_hour: Option<u8>,
    // A stored None means an explicit reset to defaults on a recurring task.
    overrides: HashMap<i64, Option<Vec<u16>>>,
    custom: HashMap<i64, i64>,
    // None = delivered, Some = snoozed until the given Unix second.
    receipts: HashMap<String, Option<i64>>,
}

impl Default for Reminders {
    fn default() -> Self {
        Self {
            enabled: false,
            system: true,
            sound: true,
            recover: true,
            default_lead: Some(10),
            deadline_hour: Some(9),
            overrides: HashMap::new(),
            custom: HashMap::new(),
            receipts: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub key: String,
    pub id: i64,
    pub title: String,
    pub body: String,
    pub at: i64,
}

// Choose the first occurrence in a repeated hour. For a spring-forward gap,
// use the first valid local minute. Lead times measure real elapsed minutes.
fn local_time(day: NaiveDate, minutes: u16) -> Option<i64> {
    let start = day.and_hms_opt(0, 0, 0)? + Duration::minutes(minutes.into());
    (0..=180).find_map(|gap| {
        Local
            .from_local_datetime(&(start + Duration::minutes(gap)))
            .earliest()
            .map(|time| time.timestamp())
    })
}

impl Reminders {
    pub fn load(db: &Workspace) -> Self {
        let mut rules: Self = db
            .preference(PREFERENCE)
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        let _ = rules.inherit(db);
        rules
    }

    pub fn save(&self, db: &Workspace) -> Result<(), String> {
        let json = serde_json::to_string(self).map_err(|e| e.to_string())?;
        db.set(PREFERENCE, &json).map_err(|e| e.to_string())
    }

    /// Bearing creates the next task on completion. Propagate relative leads
    /// through any chain created by the CLI while the app was closed. Absolute
    /// reminders and delivery receipts never transfer to another occurrence.
    pub fn inherit(&mut self, db: &Workspace) -> Result<bool, String> {
        if self.overrides.is_empty() && self.custom.is_empty() && self.receipts.is_empty() {
            return Ok(false);
        }
        let items = db.reminder_lineage().map_err(|e| e.to_string())?;
        let before = self.overrides.len() + self.custom.len() + self.receipts.len();
        self.overrides.retain(|id, _| items.contains_key(id));
        self.custom.retain(|id, _| items.contains_key(id));
        let cutoff = Local::now().timestamp() - RECOVERY;
        self.receipts.retain(|key, snooze| {
            let Some((id, rest)) = key.split_once('_') else {
                return false;
            };
            let at = rest.rsplit('_').next().and_then(|t| t.parse::<i64>().ok());
            id.parse::<i64>().is_ok_and(|id| items.contains_key(&id))
                && snooze.or(at).is_some_and(|at| at >= cutoff)
        });
        let mut changed = before != self.overrides.len() + self.custom.len() + self.receipts.len();
        if !self.overrides.is_empty() {
            let children: HashMap<_, _> = items
                .iter()
                .filter_map(|(&id, &prev)| prev.map(|previous| (previous, id)))
                .collect();
            for mut id in self.overrides.keys().copied().collect::<Vec<_>>() {
                while let Some(&next) = children.get(&id) {
                    if self.overrides.contains_key(&next) {
                        break;
                    }
                    self.overrides.insert(next, self.overrides[&id].clone());
                    id = next;
                    changed = true;
                }
            }
        }
        Ok(changed)
    }

    pub fn leads(&self, id: i64) -> Option<&[u16]> {
        self.overrides.get(&id)?.as_deref()
    }

    pub fn set_leads(&mut self, id: i64, mut leads: Option<Vec<u16>>) {
        if let Some(times) = &mut leads {
            times.sort_unstable();
            times.dedup();
        }
        self.overrides.insert(id, leads);
    }

    pub fn custom(&self, id: i64) -> Option<i64> {
        self.custom.get(&id).copied()
    }

    pub fn set_custom(&mut self, id: i64, at: Option<i64>) {
        if let Some(at) = at {
            self.custom.insert(id, at);
        } else {
            self.custom.remove(&id);
        }
    }

    fn delivery_time(&self, key: &str, scheduled: i64) -> Option<i64> {
        self.receipts.get(key).copied().unwrap_or(Some(scheduled))
    }

    /// A snooze can land on a second reminder. Acknowledge every trigger
    /// that was represented by the single card returned from plan().
    pub fn mark(&mut self, items: &[Item], alert: &Alert) {
        let Some(item) = items.iter().find(|item| item.id == alert.id) else {
            return;
        };
        let mut delivered = Vec::new();
        self.visit(item, |key, scheduled, _| {
            if self.delivery_time(&key, scheduled) == Some(alert.at) {
                delivered.push(key);
            }
        });
        for key in delivered {
            self.receipts.insert(key, None);
        }
    }

    pub fn snooze(&mut self, key: &str, until: i64) {
        self.receipts.insert(key.into(), Some(until));
    }

    pub fn plan(&self, items: &[Item], now: i64) -> Vec<Alert> {
        let mut result = Vec::new();
        if !self.enabled {
            return result;
        }
        let cutoff = now.saturating_sub(if self.recover { RECOVERY } else { 60 });
        for item in items.iter().filter(|item| !item.done) {
            self.visit(item, |key, at, body| {
                if let Some(at) = self.delivery_time(&key, at)
                    && at >= cutoff
                {
                    result.push(Alert {
                        key,
                        at,
                        title: item.title.clone(),
                        body,
                        id: item.id,
                    });
                }
            });
        }
        result.sort_unstable_by(|a, b| (a.at, a.id, &a.key).cmp(&(b.at, b.id, &b.key)));
        result.dedup_by_key(|a| (a.at, a.id));
        result
    }

    /// Check even a delivered alert against the current task before acting.
    pub fn matches(&self, items: &[Item], key: &str) -> Option<i64> {
        if !self.enabled {
            return None;
        }
        let id = key.split_once('_')?.0.parse().ok()?;
        let item = items.iter().find(|item| item.id == id && !item.done)?;
        let mut valid = false;
        self.visit(item, |candidate, _, _| valid |= candidate == key);
        valid.then_some(id)
    }

    fn visit(&self, item: &Item, mut emit: impl FnMut(String, i64, String)) {
        let id = item.id;
        let leads = self.leads(id);
        let mut seen = Vec::new();
        let mut add = |kind: &str, base: i64, lead: u16, body: String| {
            let at = base - i64::from(lead) * 60;
            if !seen.contains(&at) {
                seen.push(at);
                emit(format!("{id}_{kind}_{base}_{at}"), at, body);
            }
        };
        if let (Some((start, _)), Some((day, _))) = (item.schedule.block, item.day_range())
            && let Some(base) = local_time(day, start)
        {
            for &lead in leads.unwrap_or(self.default_lead.as_slice()) {
                add(
                    "start",
                    base,
                    lead,
                    format!("Starts {} at {:02}:{:02}", day, start / 60, start % 60),
                );
            }
        }
        if let (Some(day), Some(hour)) = (item.deadline, self.deadline_hour)
            && hour < 24
            && leads != Some(&[][..])
            && let Some(base) = local_time(day, u16::from(hour) * 60)
        {
            let times = if item.schedule.block.is_some() {
                &[0][..]
            } else {
                leads.unwrap_or(&[0])
            };
            for &lead in times {
                add("due", base, lead, format!("Due {day}"));
            }
        }
        if let Some(at) = self.custom(id) {
            add("custom", at, 0, "Task reminder".into());
        }
    }
}

#[cfg(test)]
mod tests;
