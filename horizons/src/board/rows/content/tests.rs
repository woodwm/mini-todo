use super::*;
use crate::domain::Repeat;

const PAGES: [Page; 12] = [
    Page::Trash,
    Page::Settings,
    Page::Agenda,
    Page::Completed,
    Page::Inbox,
    Page::Horizons,
    Page::CalendarGrid,
    Page::Week,
    Page::Month,
    Page::Year,
    Page::Day,
    Page::Project(1),
];

// A Wednesday.
const TODAY: &str = "2026-12-23";

fn date(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn item(lane: Horizon, period: Option<&str>) -> Item {
    Item {
        priority: false,
        notes: String::new(),
        tags: String::new(),
        id: 1,
        title: "Task".into(),
        lane,
        done: false,
        completed_on: None,
        period: period.map(date),
        parent: None,
        progress: (0, 0),
        schedule: Schedule::default(),
        project: None,
        column: None,
        deadline: None,
    }
}

fn show(item: &Item, page: Page) -> RowContent<'static> {
    row_content(item, page, date(TODAY), None, false)
}

fn on_board(item: &Item, page: Page) -> RowContent<'static> {
    row_content(item, page, date(TODAY), Some("Garden"), false)
}

fn pages_where(shows: impl Fn(Page) -> bool) -> Vec<&'static str> {
    PAGES
        .into_iter()
        .filter(|&page| shows(page))
        .map(Page::title)
        .collect()
}

fn all_pages_but(hidden: &[Page]) -> Vec<&'static str> {
    pages_where(|page| !hidden.contains(&page))
}

#[::core::prelude::v1::test]
fn open_backlog_tasks_read_on_one_line() {
    let mut task = item(Horizon::Today, Some("2026-12-14"));
    task.project = Some(1);
    task.parent = Some(7);
    task.deadline = Some(date("2026-12-30"));
    task.schedule.block = Some((540, 600));
    assert_eq!(
        pages_where(|page| on_board(&task, page).waiting.is_some()),
        ["Backlog"]
    );

    let row = on_board(&task, Page::Inbox);
    assert_eq!(
        row.waiting,
        Some(Waiting {
            project: Some("Garden"),
            since: Some(("was Mon 14 Dec · due Wed 30 Dec".into(), false)),
        })
    );
    assert_eq!(
        (
            row.deadline,
            row.schedule,
            row.period,
            row.project,
            row.parent
        ),
        (None, None, None, None, None)
    );

    task.deadline = Some(date("2026-12-22"));
    assert_eq!(
        show(&task, Page::Inbox).waiting,
        Some(Waiting {
            project: None,
            since: Some(("due Tue 22 Dec".into(), true)),
        })
    );
    assert_eq!(
        show(&item(Horizon::Inbox, None), Page::Inbox).waiting,
        Some(Waiting {
            project: None,
            since: None,
        })
    );

    task.done = true;
    let row = on_board(&task, Page::Inbox);
    assert_eq!(row.waiting, None);
    assert!(row.deadline.is_some() && row.schedule.is_some() && row.period.is_some());
    assert_eq!(row.project, Some("Garden"));
    assert_eq!(row.parent, Some(7));
}

#[::core::prelude::v1::test]
fn only_backlog_links_to_the_parent() {
    let mut task = item(Horizon::Inbox, None);
    task.parent = Some(7);
    task.done = true;
    assert_eq!(
        pages_where(|page| show(&task, page).parent.is_some()),
        ["Backlog"]
    );
}

#[::core::prelude::v1::test]
fn board_name_shows_away_from_its_own_board() {
    let mut task = item(Horizon::Today, Some(TODAY));
    task.project = Some(1);
    task.done = true;
    assert_eq!(
        pages_where(|page| on_board(&task, page).project == Some("Garden")),
        all_pages_but(&[Page::Project(1)])
    );
    let unnamed = row_content(&task, Page::Day, date(TODAY), Some(""), false);
    assert_eq!(unnamed.project, None);
}

#[::core::prelude::v1::test]
fn deadline_line_says_when_and_whether_it_is_urgent() {
    let mut task = item(Horizon::Week, Some("2026-12-21"));
    assert_eq!(show(&task, Page::Day).deadline, None);
    for (day, text, urgent) in [
        ("2026-12-22", "Due: Tue 22 Dec", true),
        (TODAY, "Due: Wed 23 Dec", true),
        ("2026-12-24", "Due: Thu 24 Dec", false),
        ("2027-01-04", "Due: Mon 4 Jan 2027", false),
    ] {
        task.deadline = Some(date(day));
        assert_eq!(
            show(&task, Page::Day).deadline,
            Some(DeadlineLine {
                text: text.into(),
                urgent,
                truncate: false,
            })
        );
    }
}

#[::core::prelude::v1::test]
fn agenda_does_not_repeat_the_deadline_it_is_grouped_by() {
    let mut task = item(Horizon::Week, Some("2026-12-21"));
    task.deadline = Some(date("2026-12-30"));
    let row = on_board(&task, Page::Agenda);
    assert_eq!(
        row.deadline,
        Some(DeadlineLine {
            text: "Deadline  ·  Garden".into(),
            urgent: false,
            truncate: true,
        })
    );
    assert_eq!(row.project, None);
    assert_eq!(show(&task, Page::Agenda).deadline.unwrap().text, "Deadline");

    // A day planned before the deadline is the one Agenda groups by.
    task.lane = Horizon::Today;
    task.period = Some(date("2026-12-24"));
    let row = on_board(&task, Page::Agenda);
    assert_eq!(row.deadline.unwrap().text, "Due: Wed 30 Dec");
    assert_eq!(row.project, Some("Garden"));
}

#[::core::prelude::v1::test]
fn schedule_line_is_muted_where_time_is_already_laid_out() {
    let mut task = item(Horizon::Today, Some(TODAY));
    assert_eq!(show(&task, Page::Day).schedule, None);
    task.schedule.block = Some((540, 600));
    task.schedule.repeat = Repeat::Daily;
    let text = hours::summary(task.schedule);
    assert!(text.starts_with("09:00-10:00  ↻ "));
    assert_eq!(show(&task, Page::Day).schedule.unwrap().text, text);
    assert_eq!(
        pages_where(|page| show(&task, page)
            .schedule
            .is_some_and(|line| line.emphasized)),
        // Open Backlog tasks have no schedule line at all.
        all_pages_but(&[Page::Week, Page::Horizons, Page::CalendarGrid, Page::Inbox])
    );

    // A span names its dates instead.
    task.schedule.extra_days = 2;
    assert_eq!(show(&task, Page::Day).schedule.unwrap().text, "23–25 Dec");

    // An anchor alone still takes a line, though an empty one.
    task.schedule = Schedule {
        anchor: Some(23),
        ..Schedule::default()
    };
    assert_eq!(show(&task, Page::Day).schedule.unwrap().text, "");
}

#[::core::prelude::v1::test]
fn period_label_marks_tasks_outside_the_current_period() {
    let current = item(Horizon::Week, Some("2026-12-21"));
    let later = item(Horizon::Week, Some("2026-12-28"));
    let labelled = |item: &Item, panel_open| {
        pages_where(|page| {
            row_content(item, page, date(TODAY), None, panel_open)
                .period
                .is_some()
        })
    };
    // A board card shows any period it has.
    assert_eq!(labelled(&current, false), ["Project board"]);
    let hidden = [Page::Horizons, Page::Week, Page::Month, Page::Year];
    assert_eq!(labelled(&later, true), {
        // Open Backlog tasks say when they wait on the title line.
        let mut hidden = hidden.to_vec();
        hidden.push(Page::Inbox);
        all_pages_but(&hidden)
    });
    assert_eq!(
        labelled(&later, false),
        all_pages_but(&[
            Page::Horizons,
            Page::Week,
            Page::Month,
            Page::Year,
            Page::Inbox,
            Page::CalendarGrid,
        ])
    );
    assert_eq!(
        show(&later, Page::Day).period.as_deref(),
        Some("28 Dec 2026 – 3 Jan 2027")
    );

    let mut done = later;
    done.done = true;
    assert!(show(&done, Page::Inbox).period.is_some());

    // No period is the current one for a task without a date, but a dated lane
    // still waiting for its date says so.
    let undated = item(Horizon::Inbox, None);
    assert!(labelled(&undated, true).is_empty());
    let unfiled = item(Horizon::Week, None);
    assert_eq!(
        show(&unfiled, Page::Project(1)).period.as_deref(),
        Some("Choose a date")
    );
}

#[::core::prelude::v1::test]
fn period_label_is_left_to_the_schedule_line_of_a_span() {
    let mut span = item(Horizon::Today, Some("2026-12-28"));
    span.schedule.extra_days = 1;
    assert!(pages_where(|page| show(&span, page).period.is_some()).is_empty());
}

#[::core::prelude::v1::test]
fn agenda_labels_a_day_only_when_the_deadline_comes_first() {
    let mut task = item(Horizon::Today, Some("2026-12-28"));
    assert_eq!(show(&task, Page::Agenda).period, None);
    for deadline in ["2026-12-28", "2026-12-30"] {
        task.deadline = Some(date(deadline));
        assert_eq!(show(&task, Page::Agenda).period, None);
    }
    task.deadline = Some(date("2026-12-24"));
    assert_eq!(
        show(&task, Page::Agenda).period.as_deref(),
        Some("Mon 28 Dec")
    );
    task.period = None;
    assert_eq!(show(&task, Page::Agenda).period, None);
}

#[::core::prelude::v1::test]
fn subtasks_draw_a_bar_or_a_count() {
    let mut task = item(Horizon::Year, Some("2026-01-01"));
    assert!(pages_where(|page| show(&task, page).subtasks.is_some()).is_empty());

    task.progress = (1, 4);
    for page in [Page::Inbox, Page::Project(1)] {
        assert_eq!(
            show(&task, page).subtasks,
            Some(Subtasks {
                bar: None,
                label: "1 of 4 subtasks".into(),
            })
        );
    }
    assert_eq!(
        show(&task, Page::Day).subtasks,
        Some(Subtasks {
            bar: Some(0.25),
            label: "1 of 4".into(),
        })
    );
    task.progress = (0, 1);
    assert_eq!(
        show(&task, Page::Inbox).subtasks.unwrap().label,
        "0 of 1 subtask"
    );

    for (lane, without_bar) in [
        (Horizon::Today, vec![]),
        (Horizon::Week, vec![Page::Week, Page::Month]),
        (Horizon::Month, vec![Page::Month, Page::Year]),
        (Horizon::Year, vec![Page::Year]),
        (Horizon::Lifetime, vec![]),
        (Horizon::Inbox, vec![]),
    ] {
        task.lane = lane;
        let mut hidden = vec![Page::Inbox, Page::Project(1), Page::Horizons];
        hidden.extend(without_bar);
        assert_eq!(
            pages_where(|page| show(&task, page).subtasks.unwrap().bar.is_some()),
            all_pages_but(&hidden)
        );
    }
}

#[::core::prelude::v1::test]
fn reorder_handle_follows_pages_ordered_by_hand() {
    let ordered = ["Agenda", "Backlog", "Horizons", "Project board"];
    let mut task = item(Horizon::Today, Some(TODAY));
    assert_eq!(pages_where(|page| show(&task, page).gutter), ordered);
    assert_eq!(pages_where(|page| show(&task, page).sortable), ordered);
    assert_eq!(pages_where(|page| show(&task, page).handle), ordered);
    assert_eq!(
        pages_where(|page| show(&task, page).flush_right),
        ["Horizons"]
    );

    // Horizons sorts timed tasks by the clock.
    task.schedule.block = Some((540, 600));
    assert_eq!(
        pages_where(|page| show(&task, page).handle),
        ["Agenda", "Backlog", "Project board"]
    );
    assert_eq!(pages_where(|page| show(&task, page).sortable), ordered);

    // Backlog sorts overdue tasks by date.
    task.schedule.block = None;
    task.period = Some(date("2026-12-22"));
    assert_eq!(
        pages_where(|page| show(&task, page).handle),
        ["Agenda", "Horizons", "Project board"]
    );
    assert_eq!(pages_where(|page| show(&task, page).sortable), ordered);

    task.done = true;
    assert_eq!(pages_where(|page| show(&task, page).gutter), ordered);
    assert!(pages_where(|page| show(&task, page).sortable).is_empty());
    assert!(pages_where(|page| show(&task, page).handle).is_empty());
}
