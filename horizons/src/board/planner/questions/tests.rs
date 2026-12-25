use super::*;
use crate::domain::Schedule;

fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

/// Friday.
fn today() -> NaiveDate {
    day("2026-12-25")
}

/// A task that starts its period on the date. Its title is for the assertions.
fn task(title: &str, lane: Horizon, date: &str) -> Item {
    Item {
        priority: false,
        notes: String::new(),
        tags: String::new(),
        id: 0,
        title: title.into(),
        lane,
        done: false,
        completed_on: None,
        period: lane.start(day(date)),
        parent: None,
        progress: (0, 0),
        schedule: Schedule::default(),
        project: None,
        column: None,
        deadline: None,
    }
}

fn planner(items: Vec<Item>) -> Planner {
    let items = items.into_iter().zip(1..);
    Planner::new(
        items.map(|(item, id)| Item { id, ..item }).collect(),
        vec![],
    )
}

fn titles<'a>(items: impl IntoIterator<Item = &'a Item>) -> Vec<&'a str> {
    items.into_iter().map(|i| i.title.as_str()).collect()
}

fn at(planner: &Planner, positions: impl IntoIterator<Item = usize>) -> Vec<&str> {
    titles(positions.into_iter().map(|i| &planner.items()[i]))
}

#[test]
fn backlog_puts_missed_deadlines_first_and_new_undated_tasks_on_top() {
    use Horizon::{Inbox, Today};
    let missed = |title, date| Item {
        deadline: Some(day(date)),
        ..task(title, Inbox, date)
    };
    let done = |title| Item {
        done: true,
        ..task(title, Inbox, "2026-12-25")
    };
    let p = planner(vec![
        task("Older idea", Inbox, "2026-12-25"),
        task("Slipped Monday", Today, "2026-12-21"),
        task("Slipped Thursday", Today, "2026-12-24"),
        missed("Due Thursday", "2026-12-24"),
        missed("Due Tuesday", "2026-12-22"),
        task("Newer idea", Inbox, "2026-12-25"),
        task("Planned today", Today, "2026-12-25"),
        done("Done first"),
        done("Done last"),
    ]);
    let (overdue, undated) = p.backlog(today());
    assert_eq!(
        at(&p, overdue),
        [
            "Due Tuesday",
            "Due Thursday",
            "Slipped Thursday",
            "Slipped Monday"
        ]
    );
    assert_eq!(at(&p, undated), ["Newer idea", "Older idea"]);
    assert_eq!(p.backlog_count(today()), 6);
    assert_eq!(at(&p, p.done_without_date()), ["Done last", "Done first"]);
}

#[test]
fn a_day_follows_the_clock_in_its_column_and_puts_open_tasks_first_in_its_list() {
    let timed = |title, block, done| Item {
        schedule: Schedule {
            block: Some(block),
            ..Default::default()
        },
        done,
        ..task(title, Horizon::Today, "2026-12-25")
    };
    let p = planner(vec![
        task("Any time", Horizon::Today, "2026-12-25"),
        timed("Late", (900, 960), false),
        timed("Early", (540, 600), true),
        task("Tomorrow", Horizon::Today, "2026-12-26"),
    ]);
    let column = p.column(Placement::new(Horizon::Today, today()));
    assert_eq!(titles(column), ["Early", "Late", "Any time"]);
    assert_eq!(titles(p.day_list(today())), ["Any time", "Late", "Early"]);
}

#[test]
fn only_the_current_period_offers_earlier_open_tasks() {
    use Horizon::{Today, Week};
    let p = planner(vec![
        task("Last week", Week, "2026-12-16"),
        Item {
            done: true,
            ..task("Finished", Week, "2026-12-16")
        },
        task("This week", Week, "2026-12-25"),
        task("Yesterday", Today, "2026-12-24"),
    ]);
    let waiting = |lane, date| p.earlier_waiting(Placement::new(lane, day(date)), today());
    assert_eq!(waiting(Week, "2026-12-21"), 1);
    assert_eq!(waiting(Week, "2026-12-28"), 0);
    // Backlog holds the days that have passed.
    assert_eq!(waiting(Today, "2026-12-25"), 0);
}

#[test]
fn week_bars_cover_tasks_that_cross_either_end() {
    let span = |title, date, extra_days| Item {
        schedule: Schedule {
            extra_days,
            ..Default::default()
        },
        ..task(title, Horizon::Today, date)
    };
    let p = planner(vec![
        span("Into next week", "2026-12-27", 2),
        span("Midweek", "2026-12-23", 1),
        span("From last week", "2026-12-19", 2),
        span("One day", "2026-12-24", 0),
        span("Ended Sunday", "2026-12-18", 2),
        span("Next week", "2026-12-28", 1),
    ]);
    let bars = p.week_bars(day("2026-12-21"));
    assert_eq!(
        titles(bars.iter().map(|bar| bar.2)),
        ["From last week", "Midweek", "Into next week"]
    );
}

#[test]
fn a_year_lists_its_goals_before_each_month() {
    use Horizon::{Month, Year};
    let p = planner(vec![
        task("December", Month, "2026-12-25"),
        task("Next January", Month, "2027-01-10"),
        task("January", Month, "2026-01-10"),
        task("Goal", Year, "2026-06-01"),
    ]);
    assert_eq!(p.year_ids(today()), [4, 3, 1]);
}

#[test]
fn open_boards_leave_out_archived_boards_and_templates() {
    let board = |id, archived, template| Project {
        id,
        name: format!("Board {id}"),
        style: 0,
        favourite: false,
        archived,
        columns: vec![],
        template,
    };
    let p = Planner::new(
        vec![],
        vec![
            board(1, false, None),
            board(2, true, None),
            board(3, false, Some(vec![])),
        ],
    );
    assert_eq!(p.open_boards().map(|b| b.id).collect::<Vec<_>>(), [1]);
}
