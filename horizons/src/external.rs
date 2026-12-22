// Session-only calendar data. No task types, commands or storage dependencies.
use chrono::NaiveDate;
use std::collections::HashSet;

#[derive(Clone, Debug)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub color: u32,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub day: NaiveDate,
    pub title: Option<String>,
    pub id: String,
    pub source: String,
    pub start: u16,
    pub end: u16,
    pub all_day: bool,
    pub busy: bool,
    pub time: String,
}

#[derive(Default)]
pub struct Snapshot {
    pub sources: Vec<Source>,
    pub events: Vec<Event>,
}

#[derive(Default)]
pub struct Calendar {
    pub visible: bool,
    pub selected: Vec<String>,
    pub hidden: Vec<String>,
    pub preference_error: Option<String>,
    pub sources_only: bool,
    pub expanded: bool,
    pub all_day_open: bool,
    pub list_open: bool,
    pub detail: Option<String>,
    pub error: Option<String>,
    pub loading: bool,
    pub day: Option<NaiveDate>,
    generation: u64,
    snapshot: Snapshot,
}

impl Calendar {
    pub fn with_selection(selected: Vec<String>) -> Self {
        Self {
            selected,
            ..Self::default()
        }
    }

    pub fn toggle_hidden(&mut self, id: &str) {
        if !self.selected.iter().any(|s| s == id) {
            return;
        }
        if let Some(index) = self.hidden.iter().position(|s| s == id) {
            self.hidden.remove(index);
        } else {
            self.hidden.push(id.to_owned());
        }
        self.invalidate();
    }

    pub fn requested_sources(&self) -> Vec<String> {
        if self.sources_only {
            return Vec::new();
        }
        self.selected
            .iter()
            .filter(|s| !self.hidden.contains(s))
            .cloned()
            .collect()
    }

    pub fn current(&self, ticket: u64) -> bool {
        self.generation == ticket
    }

    pub fn begin(&mut self, day: NaiveDate) -> u64 {
        if self.day != Some(day) {
            self.detail = None;
            self.snapshot.events.clear();
        }
        self.day = Some(day);
        self.generation += 1;
        self.loading = true;
        self.error = None;
        self.generation
    }

    pub fn sources(&self) -> &[Source] {
        &self.snapshot.sources
    }

    pub fn source(&self, id: &str) -> Option<&Source> {
        self.sources().iter().find(|s| s.id == id)
    }

    pub fn events(&self, day: NaiveDate) -> &[Event] {
        if self.visible {
            let events = &self.snapshot.events;
            let first = events.partition_point(|e| e.day < day);
            &events[first..events.partition_point(|e| e.day <= day)]
        } else {
            &[]
        }
    }

    pub fn missing_count(&self) -> usize {
        if self.loading || self.day.is_none() || self.error.is_some() {
            return 0;
        }
        self.selected
            .iter()
            .filter(|id| self.source(id).is_none())
            .count()
    }

    pub fn forget_missing(&mut self) {
        if self.missing_count() > 0 {
            self.selected
                .retain(|id| self.snapshot.sources.iter().any(|s| &s.id == id));
        }
    }

    pub fn invalidate(&mut self) {
        self.generation += 1;
        self.day = None;
        self.loading = false;
        self.error = None;
        self.detail = None;
        self.snapshot.events.clear();
    }

    pub fn hide(&mut self) {
        self.invalidate();
        self.visible = false;
        self.snapshot.sources.clear();
        self.expanded = false;
        self.list_open = false;
        self.all_day_open = false;
    }

    pub fn disconnect(&mut self) {
        self.hide();
        self.selected.clear();
        self.hidden.clear();
    }

    pub fn apply(&mut self, ticket: u64, result: Result<Snapshot, String>) {
        if !self.visible || ticket != self.generation || !self.loading {
            return;
        }
        self.loading = false;
        let mut data = match result {
            Ok(data) => data,
            Err(error) => {
                self.snapshot = Snapshot::default();
                self.detail = None;
                self.error = Some(error);
                return;
            }
        };
        data.sources
            .sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        let mut seen = HashSet::new();
        data.sources.retain(|s| seen.insert(s.id.clone()));
        let mut seen = HashSet::new();
        data.events.retain(|event| {
            !self.sources_only
                && self.selected.contains(&event.source)
                && !self.hidden.contains(&event.source)
                && data.sources.iter().any(|s| s.id == event.source)
                && (event.all_day || (event.start < event.end && event.end <= 1440))
                && seen.insert((event.day, event.id.clone()))
        });
        data.events
            .sort_by(|a, b| (a.day, a.start, a.end, &a.id).cmp(&(b.day, b.start, b.end, &b.id)));
        if self
            .detail
            .as_ref()
            .is_some_and(|id| !data.events.iter().any(|e| &e.id == id))
        {
            self.detail = None;
        }
        self.snapshot = data;
    }
}

pub fn demo(day: NaiveDate) -> Snapshot {
    let sources = vec![
        Source {
            id: "sample-work".into(),
            name: "University".into(),
            color: 0x4783ac,
        },
        Source {
            id: "sample-home".into(),
            name: "Personal".into(),
            color: 0x37917a,
        },
    ];
    let events = [
        (0, 0, 1440, true, false, "All day"),
        (0, 540, 600, false, true, "09:00 – 10:00"),
        (0, 570, 630, false, true, "09:30 – 10:30"),
        (0, 780, 810, false, false, "13:00 – 13:30 · Free"),
        (1, 0, 75, false, true, "← Yesterday 23:00 – 01:15"),
        (1, 1020, 1080, false, true, "17:00 – 18:00"),
    ]
    .into_iter()
    .enumerate()
    .map(|(n, (source, start, end, all_day, busy, time))| Event {
        day,
        title: None,
        id: format!("demo-{day}-{n}"),
        source: sources[source].id.clone(),
        start,
        end,
        all_day,
        busy,
        time: time.into(),
    })
    .collect();
    Snapshot { sources, events }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_selection_is_independent_of_temporary_visibility_and_source_discovery() {
        let day = "2028-02-29".parse().unwrap();
        let selected = vec!["sample-home".to_owned(), "sample-work".to_owned()];
        let mut c = Calendar::with_selection(selected.clone());
        assert!(!c.visible);
        c.visible = true;
        c.sources_only = true;
        assert!(c.requested_sources().is_empty());
        let ticket = c.begin(day);
        c.apply(ticket, Ok(demo(day)));
        assert_eq!(c.sources().len(), 2);
        assert!(c.events(day).is_empty());
        c.sources_only = false;
        let old = c.begin(day);
        c.toggle_hidden("sample-work");
        c.apply(old, Ok(demo(day)));
        assert!(c.events(day).is_empty());
        assert_eq!(c.requested_sources(), ["sample-home"]);
        let next = c.begin(day);
        c.apply(next, Ok(demo(day)));
        assert_eq!(c.events(day).len(), 2);
        assert_eq!(c.selected, selected);
        let restored = Calendar::with_selection(c.selected.clone());
        assert!(restored.hidden.is_empty() && !restored.visible);
        c.disconnect();
        assert!(c.selected.is_empty() && c.hidden.is_empty());
    }

    #[test]
    fn missing_source_keeps_remaining_events_and_can_be_forgotten() {
        let day = "2028-02-29".parse().unwrap();
        let mut c = Calendar {
            visible: true,
            selected: vec!["sample-work".into(), "sample-home".into()],
            ..Default::default()
        };
        let ticket = c.begin(day);
        let mut partial = demo(day);
        partial.sources.retain(|s| s.id == "sample-home");
        c.apply(ticket, Ok(partial));
        assert_eq!(c.missing_count(), 1);
        assert_eq!(c.events(day).len(), 2);
        assert!(c.events(day).iter().all(|e| e.source == "sample-home"));
        let ticket = c.begin(day);
        c.apply(ticket, Ok(demo(day)));
        assert_eq!(c.missing_count(), 0);
        assert_eq!(c.events(day).len(), 6);
        let ticket = c.begin(day);
        c.apply(ticket, Err("offline".into()));
        c.forget_missing();
        assert_eq!(c.selected.len(), 2);
        let ticket = c.begin(day);
        let mut partial = demo(day);
        partial.sources.retain(|s| s.id == "sample-home");
        c.apply(ticket, Ok(partial));
        c.forget_missing();
        assert_eq!(c.selected, ["sample-home"]);
        assert_eq!(c.events(day).len(), 2);
        assert_eq!(c.missing_count(), 0);
    }

    #[test]
    fn snapshots_are_bound_to_session_day_and_selection() {
        let day: NaiveDate = "2028-02-29".parse().unwrap();
        let mut c = Calendar {
            visible: true,
            selected: vec!["sample-work".into()],
            ..Default::default()
        };
        let old = c.begin(day.pred_opt().unwrap());
        let now = c.begin(day);
        let mut data = demo(day);
        data.events.push(data.events[1].clone());
        c.apply(now, Ok(data));
        c.apply(old, Ok(Snapshot::default()));
        assert_eq!(c.events(day).len(), 4);
        assert!(c.events(day.pred_opt().unwrap()).is_empty());
        c.detail = Some(c.events(day)[0].id.clone());
        let ticket = c.begin(day);
        let mut empty = demo(day);
        empty.events.clear();
        c.apply(ticket, Ok(empty));
        assert!(c.detail.is_none() && c.events(day).is_empty() && c.error.is_none());
        let ticket = c.begin(day);
        c.apply(ticket, Ok(Snapshot::default()));
        assert_eq!(c.missing_count(), 1);
        let ticket = c.begin(day);
        c.hide();
        c.visible = true;
        c.apply(ticket, Ok(demo(day)));
        assert!(c.events(day).is_empty() && c.sources().is_empty());
        assert_eq!(c.selected.len(), 1);
        c.disconnect();
        assert!(c.selected.is_empty());
    }
}
