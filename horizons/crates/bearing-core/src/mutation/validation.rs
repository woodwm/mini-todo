//! Translate an authorized operation against the current transaction's item.
use super::{Cadence, Code, Error, Lane, Operation, Patch, Result, When};
use crate::{
    application::document::{normalize_tags, note_text, task_title},
    domain::{Change, Column, Horizon, Item, Placement, Project, Repeat, Schedule},
    service::{ApiHorizon, Assignment},
};
use chrono::NaiveDate;
use mini_todo_core::ids::MAX_SAFE_ID;
use std::collections::HashSet;

fn patch_error(field: &'static str) -> Error {
    Error::new(Code::InvalidPatch).field(field)
}

fn title(value: &str) -> Result<String> {
    let text = task_title(value).map_err(|_| patch_error("title"))?;
    if text.chars().count() > 1000 {
        return Err(patch_error("title"));
    }
    Ok(text.to_owned())
}

/// The name of a board or column.
fn name(value: &str) -> Result<String> {
    let text = task_title(value).map_err(|_| patch_error("name"))?;
    if text.chars().count() > 200 {
        return Err(patch_error("name"));
    }
    Ok(text.to_owned())
}

fn columns(lanes: &[Lane], current: &[Column]) -> Result<Vec<Column>> {
    let mut seen = HashSet::new();
    if lanes.is_empty() || lanes.len() > 100 {
        return Err(patch_error("columns"));
    }
    lanes
        .iter()
        .map(|lane| {
            if !(0..=MAX_SAFE_ID).contains(&lane.id.0) || !seen.insert(lane.id.0) {
                return Err(Error::new(Code::InvalidId).field("columns"));
            }
            Ok(Column {
                id: lane.id.0,
                name: name(&lane.name)?,
                color: lane.color.into(),
                collapsed: current.iter().any(|c| c.id == lane.id.0 && c.collapsed),
            })
        })
        .collect()
}

/// The change for an operation on a board. `created` is the ID of a new one.
pub(super) fn translate_board(
    op: &Operation,
    board: Option<&Project>,
    created: i64,
    day: NaiveDate,
) -> Result<Change> {
    if let Operation::CreateProject {
        name: value,
        style,
        columns: lanes,
    } = op
    {
        let board = Project {
            id: created,
            name: name(value)?,
            style: (*style).into(),
            columns: columns(lanes, &[])?,
            favourite: false,
            archived: false,
            template: None,
        };
        return Ok(Change::Start(board, vec![], day));
    }
    let board = board.ok_or(Code::ProjectNotFound)?;
    match op {
        Operation::RenameProject { name: value, .. } => {
            Ok(Change::Project(board.id, Some(name(value)?)))
        }
        Operation::SetColumns { columns: lanes, .. } => Ok(Change::Layout(
            board.id,
            columns(lanes, &board.columns)?,
            vec![],
        )),
        Operation::DeleteProject { .. } => Ok(Change::Project(board.id, None)),
        _ => Err(Code::InvalidOperation.into()),
    }
}

fn tag(value: &str) -> Result<String> {
    if value.contains(',') || value.chars().any(char::is_control) {
        return Err(patch_error("tags"));
    }
    let tag = normalize_tags(value);
    if tag.is_empty() {
        return Err(patch_error("tags"));
    }
    Ok(tag)
}

fn tags(current: &str, add: &[String], remove: &[String]) -> Result<String> {
    if add.is_empty() && remove.is_empty() {
        return Ok(current.to_owned());
    }
    if add.len() > 100 || remove.len() > 100 {
        return Err(patch_error("tags"));
    }
    let removed: HashSet<_> = remove
        .iter()
        .map(|s| tag(s).map(|t| t.to_lowercase()))
        .collect::<Result<_>>()?;
    let existing = normalize_tags(current);
    let mut kept: Vec<_> = existing
        .split(", ")
        .filter(|s| !s.is_empty() && !removed.contains(&s.to_lowercase()))
        .map(str::to_owned)
        .collect();
    let mut seen: HashSet<_> = kept.iter().map(|s| s.to_lowercase()).collect();
    for value in add {
        let tag = tag(value)?;
        let key = tag.to_lowercase();
        if removed.contains(&key) {
            return Err(patch_error("tags"));
        }
        if seen.insert(key) {
            kept.push(tag);
        }
    }
    if kept.len() > 100 {
        return Err(patch_error("tags"));
    }
    let result = kept.join(", ");
    Ok(if result == existing {
        current.to_owned()
    } else {
        result
    })
}

fn schedule_error(field: &'static str) -> Error {
    Error::new(Code::InvalidSchedule).field(field)
}

fn valid_date(date: NaiveDate, field: &'static str) -> Result<NaiveDate> {
    if !Placement::valid_date(date) {
        return Err(schedule_error(field));
    }
    Ok(date)
}

fn minutes(value: &str, field: &'static str) -> Result<u16> {
    let [h1, h2, b':', m1, m2] = *value.as_bytes() else {
        return Err(schedule_error(field));
    };
    if ![h1, h2, m1, m2].iter().all(u8::is_ascii_digit) {
        return Err(schedule_error(field));
    }
    let hour = u16::from((h1 - b'0') * 10 + (h2 - b'0'));
    let minute = u16::from((m1 - b'0') * 10 + (m2 - b'0'));
    if minute >= 60 || hour * 60 + minute > 1440 {
        return Err(schedule_error(field));
    }
    Ok(hour * 60 + minute)
}

impl From<Cadence> for Repeat {
    fn from(cadence: Cadence) -> Self {
        match cadence {
            Cadence::Off => Self::Off,
            Cadence::Daily => Self::Daily,
            Cadence::Weekly => Self::Weekly,
            Cadence::Monthly => Self::Monthly,
            Cadence::Yearly => Self::Yearly,
        }
    }
}

fn placement(when: &When, previous: Repeat, day: NaiveDate) -> Result<(Placement, Schedule)> {
    let lane = match when.horizon {
        ApiHorizon::Day => Horizon::Today,
        ApiHorizon::Week => Horizon::Week,
        ApiHorizon::Month => Horizon::Month,
        ApiHorizon::Year => Horizon::Year,
        ApiHorizon::Lifetime => Horizon::Lifetime,
        ApiHorizon::Inbox => Horizon::Inbox,
    };
    let date = match (lane.undated(), when.date) {
        (true, None) => day,
        (false, Some(d)) => valid_date(d, "date")?,
        _ => return Err(schedule_error("date")),
    };
    let place = Placement::new(lane, date);
    if lane != Horizon::Today {
        if when.end_date.is_some()
            || when.start.is_some()
            || when.end.is_some()
            || when.repeat.is_some_and(|r| r != Cadence::Off)
        {
            return Err(schedule_error("schedule"));
        }
        return Ok((place, Schedule::default()));
    }

    let end_date = valid_date(when.end_date.unwrap_or(date), "end_date")?;
    let extra_days =
        u32::try_from((end_date - date).num_days()).map_err(|_| schedule_error("end_date"))?;
    let block = match (&when.start, &when.end) {
        (None, None) => None,
        (Some(start), Some(end)) if extra_days == 0 => {
            let start = minutes(start, "start")?;
            let end = minutes(end, "end")?;
            if !Schedule::valid_block(start, end) {
                return Err(schedule_error("end"));
            }
            Some((start, end))
        }
        _ => return Err(schedule_error("schedule")),
    };
    let repeat = when.repeat.map(Repeat::from).unwrap_or(if extra_days == 0 {
        previous
    } else {
        Repeat::Off
    });
    if repeat != Repeat::Off && !Schedule::single_day(place, extra_days) {
        return Err(schedule_error("repeat"));
    }
    let schedule =
        Schedule::new(place, extra_days, block, repeat).map_err(|_| schedule_error("schedule"))?;
    Ok((place, schedule))
}

pub(super) fn translate(
    op: &Operation,
    item: Option<&Item>,
    parent: Option<i64>,
    day: NaiveDate,
) -> Result<Change> {
    let assignment = op.board().map(|b| Assignment {
        project: b.id,
        column: b.column_id,
    });
    if op.parent().is_some() != parent.is_some()
        || parent.is_some_and(|id| id <= 0 || item.is_some_and(|i| i.id == id))
    {
        return Err(Code::InvalidParent.into());
    }
    if let Operation::CreateTask {
        title: value,
        schedule,
        ..
    } = op
    {
        let (place, schedule) = match schedule {
            Some(when) => placement(when, Repeat::Off, day)?,
            None => (Placement::new(Horizon::Inbox, day), Schedule::default()),
        };
        return Ok(Change::Create {
            title: title(value)?,
            place,
            parent,
            schedule,
            project: assignment.map(Assignment::target),
        });
    }
    let item = item.ok_or(Code::TaskNotFound)?;
    let id = item.id;
    match op {
        Operation::CreateTask { .. }
        | Operation::CreateProject { .. }
        | Operation::RenameProject { .. }
        | Operation::SetColumns { .. }
        | Operation::DeleteProject { .. } => Err(Code::InvalidOperation.into()),
        Operation::DeleteTask { .. } => Ok(Change::Delete(id)),
        Operation::OrderTasks { tasks, .. } => {
            Ok(Change::Order(tasks.iter().map(|t| t.0).collect()))
        }
        Operation::UpdateTask {
            title: value,
            notes,
            add_tags,
            remove_tags,
            ..
        } => {
            if value.unchanged()
                && notes.unchanged()
                && add_tags.is_empty()
                && remove_tags.is_empty()
            {
                return Err(Code::InvalidPatch.into());
            }
            let title = match value {
                Patch::Set(s) => title(s)?,
                Patch::Unchanged => item.title.clone(),
                Patch::Clear => return Err(patch_error("title")),
            };
            let notes = match notes {
                Patch::Unchanged => item.notes.clone(),
                Patch::Clear => String::new(),
                Patch::Set(s) if s.len() <= 64 * 1024 => {
                    note_text(s).map_err(|_| patch_error("notes"))?.to_owned()
                }
                Patch::Set(_) => return Err(patch_error("notes")),
            };
            Ok(Change::Details(
                id,
                title,
                notes,
                tags(&item.tags, add_tags, remove_tags)?,
            ))
        }
        Operation::SetPriority { priority, .. } => Ok(Change::Priority(id, *priority)),
        Operation::SetCompletion { completed, .. } => Ok(Change::Complete(id, *completed)),
        Operation::SetDeadline { deadline, .. } => Ok(Change::Deadline(
            id,
            deadline.map(|d| valid_date(d, "deadline")).transpose()?,
        )),
        Operation::SetParent { .. } => Ok(Change::Link(id, parent)),
        Operation::AssignTask { .. } => Ok(Change::Assign(id, assignment.map(Assignment::target))),
        Operation::SetSchedule { schedule, .. } => {
            let (place, schedule) = placement(schedule, item.schedule.repeat, day)?;
            Ok(item.edit(item.title.clone(), place, schedule))
        }
        Operation::SetRecurrence { repeat, .. } => {
            if *repeat != Cadence::Off
                && !Schedule::single_day(item.placement(day), item.schedule.extra_days)
            {
                return Err(schedule_error("repeat"));
            }
            let schedule = Schedule {
                repeat: (*repeat).into(),
                ..item.schedule
            };
            Ok(item.edit(item.title.clone(), item.placement(day), schedule))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn day() -> NaiveDate {
        "2028-02-29".parse().unwrap()
    }

    fn task() -> Item {
        Item {
            id: 1,
            title: "Draft".into(),
            notes: "Keep".into(),
            tags: "Work, Old".into(),
            done: false,
            completed_on: None,
            priority: false,
            project: None,
            column: None,
            parent: None,
            progress: (0, 0),
            deadline: None,
            lane: Horizon::Today,
            period: Some(day()),
            schedule: Schedule {
                repeat: Repeat::Monthly,
                anchor: Some(31),
                block: Some((600, 660)),
                extra_days: 0,
            },
        }
    }

    fn edit(item: &Item, mut op: Value) -> Result<Change> {
        op["target"] = json!({"id":"1","expected_revision":"1"});
        translate(
            &serde_json::from_value(op).unwrap(),
            Some(item),
            None,
            day(),
        )
    }

    #[test]
    fn title_and_patch_limits_only_apply_to_supplied_fields() {
        assert!(title("  ").is_err());
        assert!(title(&"世".repeat(1000)).is_ok());
        assert!(title(&"世".repeat(1001)).is_err());
        let mut item = task();
        item.title = "M".repeat(1100);
        item.notes = "零".repeat(65536);
        let change = edit(
            &item,
            json!({"op":"update_task","remove_tags":["#OLD"],"add_tags":["work","#资料"]}),
        )
        .unwrap();
        let Change::Details(_, name, notes, tags) = change else {
            panic!()
        };
        assert_eq!(name, item.title);
        assert_eq!(notes, item.notes);
        assert_eq!(tags, "Work, 资料");
        let clear = edit(&item, json!({"op":"update_task","notes":null})).unwrap();
        assert!(matches!(clear,Change::Details(_,_,notes,_) if notes.is_empty()));
        for patch in [
            json!({"op":"update_task"}),
            json!({"op":"update_task","title":null}),
            json!({"op":"update_task","notes":"é".repeat(32769)}),
            json!({"op":"update_task","add_tags":["#"]}),
            json!({"op":"update_task","add_tags":["one,two"]}),
            json!({"op":"update_task","add_tags":["one"],"remove_tags":["#One"]}),
            json!({"op":"update_task","add_tags":vec!["a";101]}),
        ] {
            assert_eq!(edit(&item, patch).err().unwrap().code, Code::InvalidPatch);
        }
    }

    #[test]
    fn patch_and_document_agree_on_unicode_and_preserving_untouched_fields() {
        let mut item = task();
        item.tags = " #Work, work,  资料 ".into();
        item.title = format!("  {} ", "世".repeat(1100));
        let change = edit(&item, json!({"op":"update_task","notes":"After"})).unwrap();
        assert!(
            matches!(change, Change::Details(_, t, n, tags) if t == item.title && n == "After" && tags == item.tags)
        );
        assert_eq!(title("　新しい　").unwrap(), "新しい");
        assert_eq!(
            tags("", &[" #Été".into(), "été".into(), "#资料 ".into()], &[]).unwrap(),
            "Été, 资料"
        );
        for patch in [
            json!({"op":"update_task","title":"　 "}),
            json!({"op":"update_task","title":"a\0b"}),
            json!({"op":"update_task","notes":"a\0b"}),
            json!({"op":"update_task","add_tags":["a\0b"]}),
        ] {
            assert_eq!(edit(&item, patch).err().unwrap().code, Code::InvalidPatch);
        }
    }

    #[test]
    fn preserving_and_reanchoring_monthly_repeats() {
        let item = task();
        let schedule = |date: &str| {
            let op = json!({"op":"set_schedule","schedule":{
                "horizon":"day","date":date,"start":"23:15","end":"24:00"}});
            let Change::Edit(_, _, _, s) = edit(&item, op).unwrap() else {
                panic!()
            };
            s
        };
        let same = schedule("2028-02-29");
        assert_eq!(same.anchor, Some(31));
        assert_eq!(same.repeat, Repeat::Monthly);
        assert_eq!(same.block, Some((1395, 1440)));
        assert_eq!(schedule("2028-03-01").anchor, None);
        let off = edit(&item, json!({"op":"set_recurrence","repeat":"off"})).unwrap();
        assert!(
            matches!(off,Change::Edit(_,_,_,s) if s.anchor.is_none() && s.repeat==Repeat::Off && s.block == item.schedule.block)
        );
        let moved = edit(
            &item,
            json!({"op":"set_schedule","schedule":{"horizon":"inbox"}}),
        )
        .unwrap();
        assert!(
            matches!(moved, Change::Edit(_,_,p,s) if p.lane==Horizon::Inbox && s == Schedule::default())
        );
    }

    #[test]
    fn schedule_constraints_are_checked_before_storage() {
        let item = task();
        for schedule in [
            json!({"horizon":"week"}),
            json!({"horizon":"inbox","date":"2028-02-29"}),
            json!({"horizon":"year","date":"2028-02-29","repeat":"weekly"}),
            json!({"horizon":"day","date":"0000-01-01"}),
            json!({"horizon":"day","date":"2028-02-29","end_date":"2028-02-28"}),
            json!({"horizon":"day","date":"2028-02-29","start":"11:00"}),
            json!({"horizon":"day","date":"2028-02-29","start":"9:00","end":"11:00"}),
            json!({"horizon":"day","date":"2028-02-29","start":"09:00","end":"24:01"}),
            json!({"horizon":"day","date":"2028-02-29","start":"11:00","end":"11:00"}),
            json!({"horizon":"day","date":"2028-02-29","end_date":"2028-03-01","repeat":"daily"}),
            json!({"horizon":"day","date":"2028-02-29","end_date":"2028-03-01","start":"09:00","end":"11:00"}),
        ] {
            let result = edit(&item, json!({"op":"set_schedule","schedule":schedule}));
            assert_eq!(
                result.err().unwrap().code,
                Code::InvalidSchedule,
                "{schedule}"
            );
        }
        let mut span = task();
        span.schedule = Schedule {
            extra_days: 2,
            ..Default::default()
        };
        assert_eq!(
            edit(&span, json!({"op":"set_recurrence","repeat":"daily"}))
                .err()
                .unwrap()
                .code,
            Code::InvalidSchedule
        );
    }
}
