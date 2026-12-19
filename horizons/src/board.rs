use crate::store::{self, Change, Horizon, Item};
use chrono::{Datelike, Duration, Local, Months, NaiveDate};
use store::{Placement, Project, Repeat, Schedule};
#[path = "actions.rs"]
mod actions;
#[path = "calendar.rs"]
mod calendar;
#[path = "days.rs"]
mod days;
#[path = "hours.rs"]
mod hours;
#[path = "inbox.rs"]
mod inbox;
#[path = "kanban.rs"]
mod kanban;
#[path = "months.rs"]
mod months;
#[path = "navigation.rs"]
mod navigation;
#[path = "templates.rs"]
mod templates;
pub(crate) use templates::seed_board_demo;
#[path = "weeks.rs"]
mod weeks;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Page {
    Inbox,
    Horizons,
    Calendar,
    Days,
    Weeks,
    Months,
    Hours,
    Project(i64),
}

impl Page {
    const ALL: [Self; 7] = [
        Self::Inbox,
        Self::Horizons,
        Self::Calendar,
        Self::Hours,
        Self::Days,
        Self::Weeks,
        Self::Months,
    ];
    fn is_planner(self) -> bool {
        matches!(self, Self::Days | Self::Weeks | Self::Months)
    }
    fn title(self) -> &'static str {
        match self {
            Self::Inbox => "Inbox",
            Self::Horizons => "Horizons",
            Self::Calendar => "Calendar",
            Self::Days => "Days",
            Self::Weeks => "Weeks",
            Self::Months => "Months",
            Self::Hours => "Hours",
            Self::Project(_) => "Project board",
        }
    }
}

fn today_date() -> NaiveDate {
    Local::now().date_naive()
}

use gpui_kit::{
    component::input::{Input, InputEvent, InputState},
    prelude::FluentBuilder,
    *,
};
use mini_todo_core::Database;
use std::sync::Arc;

#[derive(Clone, Copy)]
struct Palette {
    paper: Rgba,
    ink: Rgba,
    muted: Rgba,
    line: Rgba,
    wash: Rgba,
    accent: Rgba,
    today: Rgba,
}

impl Palette {
    fn new(dark: bool) -> Self {
        let color = |light, night| rgb(if dark { night } else { light });
        Self {
            paper: color(0xfffefa, 0x1e2024),
            ink: color(0x292c36, 0xf1eee6),
            muted: color(0x696d78, 0xbbbcc6),
            line: color(0xe8e6e0, 0x363940),
            wash: color(0xf4f2ee, 0x2b2e35),
            accent: color(0xb14426, 0xffa07c),
            today: color(0xfff8f2, 0x282425),
        }
    }
}

// Rasterize once at Retina resolution. GPUI caches the image across frames.
fn landscape() -> Arc<RenderImage> {
    let tree = resvg::usvg::Tree::from_data(
        include_bytes!("../assets/landscape.svg"),
        &Default::default(),
    )
    .expect("valid landscape");
    let mut pixels = resvg::tiny_skia::Pixmap::new(3000, 330).unwrap();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(3., 3.),
        &mut pixels.as_mut(),
    );
    // GPUI expects BGRA. Pass the pixels directly to avoid encoding and
    // asynchronously decoding a PNG during the first frame.
    let mut bytes = pixels.take();
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(3000, 330, bytes).expect("landscape dimensions");
    Arc::new(RenderImage::new([image::Frame::new(buffer)]))
}

#[derive(Clone, Copy)]
enum Panel {
    Menu(i64),
    BoardMenu(i64),
    MoveCard(i64, i64),
    ColumnMenu(i64, i64),
    ColumnName(i64, Option<i64>),
    RemoveColumn(i64, i64),
    Deadline(i64),
    Search(Option<i64>),
    Boards(Option<i64>),
    BoardName(Option<i64>),
    ConfirmDelete(i64),
    ConfirmBoard(i64),
    ConfirmMove(i64, Placement),
    Rename(i64),
    Pages,
    Earlier(Horizon),
    List(Placement),
    Inspect(i64),
    New(Option<i64>),
    Edit(i64),
}

type CaptureKey = (Page, Horizon, Option<NaiveDate>, Option<i64>);
pub struct Board {
    db: Arc<Database>,
    items: Vec<Item>,
    projects: Vec<Project>,
    draft: templates::Draft,
    lists: std::collections::HashSet<i64>,
    adding_card: Option<(i64, i64)>,
    expanded: bool,
    inline: Option<(Page, Placement)>,
    capture_key: Option<CaptureKey>,
    drafts: std::collections::HashMap<CaptureKey, String>,
    query: Entity<InputState>,
    time: Entity<InputState>,
    repeat: Repeat,
    timeline: ScrollHandle,
    demo: bool,
    sky: Arc<RenderImage>,
    panel: Option<Panel>,
    position: Point<Pixels>,
    lane: Horizon,
    page: Page,
    capture: Entity<InputState>,
    captured: Option<String>,
    show_completed: bool,
    sidebar: bool,
    selected: NaiveDate,
    agenda: ScrollHandle,
    month_scroll: ScrollHandle,
    periods: [NaiveDate; 5],
    last_day: NaiveDate,
    date_input: Entity<InputState>,
    focus: FocusHandle,
    undo: Vec<Change>,
    input: Entity<InputState>,
    busy: bool,
    error: Option<String>,
}

impl Board {
    pub fn new(
        db: Arc<Database>,
        items: Vec<Item>,
        projects: Vec<Project>,
        demo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Enter a title…"));
        cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.save(cx)
            }
        })
        .detach();
        let date_input = cx.new(|cx| InputState::new(window, cx).placeholder("YYYY-MM-DD"));
        cx.subscribe_in(&date_input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.save(cx)
            }
        })
        .detach();
        let capture = cx.new(|cx| InputState::new(window, cx).placeholder("Add a task or idea…"));
        cx.subscribe_in(&capture, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.capture_item(cx)
            }
        })
        .detach();
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search tasks and goals…"));
        cx.subscribe_in(&query, window, |_, _, _: &InputEvent, _, cx| cx.notify())
            .detach();
        let time = cx.new(|cx| InputState::new(window, cx).placeholder("09:00-10:00"));
        cx.subscribe_in(&time, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.save(cx)
            }
        })
        .detach();
        let now = today_date();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(60))
                    .await;
                if this
                    .update(cx, |board, cx| {
                        if board.page == Page::Hours || board.last_day != today_date() {
                            cx.notify()
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let demo_board = if demo && std::env::args().any(|a| a == "--board-demo") {
            projects
                .iter()
                .find(|b| !b.archived && b.template.is_none())
                .map(|b| b.id)
        } else {
            None
        };
        let board = Self {
            db,
            projects,
            draft: Default::default(),
            lists: Default::default(),
            adding_card: None,
            expanded: false,
            inline: None,
            capture_key: None,
            drafts: Default::default(),
            query,
            time,
            repeat: Repeat::Off,
            timeline: ScrollHandle::new(),
            page: if let Some(id) = demo_board {
                Page::Project(id)
            } else if std::env::args().any(|a| a == "--hours") {
                Page::Hours
            } else if std::env::args().any(|a| a == "--inbox") {
                Page::Inbox
            } else if std::env::args().any(|a| a == "--months") {
                Page::Months
            } else if std::env::args().any(|a| a == "--weeks") {
                Page::Weeks
            } else if std::env::args().any(|a| a == "--days") {
                Page::Days
            } else if std::env::args().any(|a| a == "--calendar") {
                Page::Calendar
            } else {
                Page::Horizons
            },
            capture,
            captured: None,
            show_completed: false,
            sidebar: true,
            selected: now,
            agenda: ScrollHandle::new(),
            month_scroll: ScrollHandle::new(),
            periods: [now; 5],
            last_day: now,
            date_input,
            focus,
            undo: Vec::new(),
            items,
            demo,
            sky: landscape(),
            panel: None,
            position: point(px(0.), px(0.)),
            lane: Horizon::Today,
            input,
            busy: false,
            error: None,
        };
        if board.page == Page::Hours {
            board.reveal_hours()
        } else if board.page == Page::Months {
            board.reveal_month(window)
        } else if board.page.is_planner() {
            board.reveal_period();
        }
        board
    }
    fn item(&self, id: i64) -> &Item {
        self.items
            .iter()
            .find(|i| i.id == id)
            .expect("visible item")
    }
    fn new_item(&mut self, at: Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        let lane = match self.page {
            Page::Inbox | Page::Project(_) => Horizon::Inbox,
            Page::Weeks => Horizon::Week,
            Page::Months => Horizon::Month,
            _ => Horizon::Today,
        };
        self.open(Panel::New(None), lane, at, w, cx)
    }
    fn add_at(
        &mut self,
        place: Placement,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.open(Panel::New(None), place.lane, at, w, cx);
        self.date_input.update(cx, |field, cx| {
            field.set_value(place.date.to_string(), w, cx)
        });
    }
    fn open(
        &mut self,
        panel: Panel,
        lane: Horizon,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let now = today_date();
        let date = match panel {
            Panel::Inspect(id) | Panel::Edit(id) => self.item(id).period.unwrap_or(now),
            Panel::New(Some(id)) => {
                let parent = self.item(id);
                if Placement::new(parent.lane, now).matches(parent) {
                    now
                } else {
                    parent.period.unwrap_or(now)
                }
            }
            Panel::Earlier(_)
            | Panel::MoveCard(..)
            | Panel::ColumnMenu(..)
            | Panel::ColumnName(..)
            | Panel::Deadline(_)
            | Panel::RemoveColumn(..)
            | Panel::BoardMenu(_)
            | Panel::Menu(_)
            | Panel::Search(_)
            | Panel::Boards(_)
            | Panel::BoardName(_)
            | Panel::Pages
            | Panel::ConfirmDelete(_)
            | Panel::ConfirmBoard(_)
            | Panel::ConfirmMove(_, _)
            | Panel::Rename(_) => now,
            Panel::List(place) => place.date,
            Panel::New(None) if lane == Horizon::Inbox => now,
            Panel::New(None)
                if matches!(self.page, Page::Calendar | Page::Hours) || self.page.is_planner() =>
            {
                self.selected
            }
            Panel::New(None) => self.periods[lane as usize],
        };
        self.date_input.update(cx, |field, cx| {
            field.set_value(date.to_string(), window, cx)
        });
        self.position = at;
        self.lane = lane;
        self.error = None;
        self.panel = Some(panel);
        self.inline = None;
        self.expanded = matches!(panel, Panel::Edit(_));
        if matches!(panel, Panel::BoardName(None)) {
            self.draft = Default::default();
        }
        if matches!(panel, Panel::Search(_)) {
            self.query.update(cx, |q, cx| {
                q.set_value("", window, cx);
                q.focus(window, cx)
            });
        }
        if matches!(
            panel,
            Panel::New(_)
                | Panel::Edit(_)
                | Panel::Rename(_)
                | Panel::BoardName(_)
                | Panel::ColumnName(..)
                | Panel::Deadline(_)
        ) {
            let schedule = if let Panel::Edit(id) = panel {
                self.item(id).schedule
            } else {
                Schedule::default()
            };
            self.repeat = schedule.repeat;
            self.time.update(cx, |t, cx| {
                t.set_value(
                    schedule.block.map(hours::range).unwrap_or_default(),
                    window,
                    cx,
                )
            });
            let title = match panel {
                Panel::ColumnName(board, Some(col)) => self.column(board, col).name.clone(),
                Panel::Deadline(id) => self
                    .item(id)
                    .deadline
                    .map(|d| d.to_string())
                    .unwrap_or_default(),
                Panel::BoardName(Some(id)) => self.project_name(id).to_owned(),
                Panel::Rename(id) | Panel::Edit(id) => self.item(id).title.clone(),
                _ => String::new(),
            };
            self.input.update(cx, |input, cx| {
                input.set_value(title, window, cx);
                input.focus(window, cx)
            });
        }
        cx.notify()
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        let title = self.input.read(cx).value().trim().to_owned();
        if let Some(Panel::Deadline(id)) = self.panel {
            let date = if title.is_empty() {
                None
            } else if let Ok(day) = title.parse::<NaiveDate>()
                && (1..=9999).contains(&day.year())
            {
                Some(day)
            } else {
                self.error = Some("Enter a deadline as YYYY-MM-DD".into());
                cx.notify();
                return;
            };
            self.write(Change::Deadline(id, date), cx);
            return;
        }
        if title.is_empty() {
            self.error = Some(
                if matches!(self.panel, Some(Panel::BoardName(_))) {
                    "Enter a name"
                } else {
                    "Enter a title"
                }
                .into(),
            );
            cx.notify();
            return;
        }
        match self.panel {
            Some(Panel::ColumnName(board, col)) => {
                self.save_column(board, col, title, cx);
                return;
            }
            Some(Panel::BoardName(project)) => {
                if self
                    .projects
                    .iter()
                    .any(|p| Some(p.id) != project && p.name.to_lowercase() == title.to_lowercase())
                {
                    self.error = Some("This board name is in use".into());
                    cx.notify();
                    return;
                }
                if let Some(id) = project {
                    self.write(Change::Project(id, Some(title)), cx)
                } else {
                    self.start_board(title, cx)
                }
                return;
            }
            Some(Panel::Rename(id)) => {
                self.write(
                    Change::Edit(id, title, self.item(id).placement(today_date())),
                    cx,
                );
                return;
            }
            Some(Panel::New(_) | Panel::Edit(_)) => {}
            _ => return,
        }
        let date = if self.lane.undated() {
            today_date()
        } else {
            let Ok(date) = self.date_input.read(cx).value().trim().parse::<NaiveDate>() else {
                self.error = Some("Use a date like 2026-12-16".into());
                cx.notify();
                return;
            };
            if !(1..=9999).contains(&date.year()) {
                self.error = Some("Use a year from 0001 to 9999".into());
                cx.notify();
                return;
            }
            date
        };
        let place = Placement::new(self.lane, date);
        let mut schedule = Schedule::default();
        if self.lane == Horizon::Today {
            let Ok(block) = hours::parse_range(self.time.read(cx).value().trim()) else {
                self.error = Some("Enter a time range like 09:00-10:30 or leave it blank.".into());
                cx.notify();
                return;
            };
            schedule.repeat = self.repeat;
            schedule.block = block;
            if let Some(Panel::Edit(id)) = self.panel {
                let old = self.item(id);
                if old.period == Some(date) && old.schedule.repeat == self.repeat {
                    schedule.anchor = old.schedule.anchor
                }
            }
        }
        let change = match self.panel {
            Some(Panel::New(parent)) => Change::Create(title, place, parent),
            Some(Panel::Edit(id)) => Change::Scheduled(id, title, place, schedule),
            _ => return,
        };
        self.commit(change, false, schedule, cx)
    }
    fn write(&mut self, change: Change, cx: &mut Context<Self>) {
        self.commit(change, false, Schedule::default(), cx)
    }
    fn undo_last(&mut self, cx: &mut Context<Self>) {
        if self.panel.is_none()
            && let Some(change) = self.undo.last().cloned()
        {
            self.commit(change, true, Schedule::default(), cx)
        }
    }
    fn commit(
        &mut self,
        change: Change,
        undoing: bool,
        schedule: Schedule,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let capture = match &change {
            Change::Create(title, _, None) if self.panel.is_none() => Some(title.clone()),
            _ => None,
        };
        let project = match &change {
            Change::Create(_, _, Some(id)) => {
                self.item(*id).project.map(|b| (b, self.item(*id).column))
            }
            Change::Create(..) => {
                if let Page::Project(id) = self.page {
                    let column = if self.panel.is_none() {
                        self.active_column(id)
                    } else {
                        None
                    };
                    Some((id, column))
                } else {
                    None
                }
            }
            _ => None,
        };
        let inverse = match &change {
            Change::Organise(id, ..) => self
                .projects
                .iter()
                .find(|b| b.id == *id)
                .map(|b| Change::Organise(*id, b.favourite, b.archived)),
            Change::Delete(id) => Some(Change::Restore(
                *id,
                self.items
                    .iter()
                    .filter(|i| i.parent == Some(*id))
                    .map(|i| i.id)
                    .collect(),
            )),
            Change::Link(id, _) => Some(Change::Link(*id, self.item(*id).parent)),
            Change::Assign(id, _) => Some(Change::Assign(
                *id,
                self.item(*id).project.map(|b| (b, self.item(*id).column)),
            )),
            Change::Deadline(id, _) => Some(Change::Deadline(*id, self.item(*id).deadline)),
            Change::Layout(id, columns, _) => {
                let restore = self
                    .items
                    .iter()
                    .filter(|i| i.project == Some(*id))
                    .filter_map(|item| {
                        let old = item.column?;
                        (!columns.iter().any(|c| c.id == old)).then_some((item.id, old))
                    })
                    .collect();
                Some(Change::Layout(
                    *id,
                    self.project(*id).columns.clone(),
                    restore,
                ))
            }
            Change::Project(id, _) => Some(Change::Project(
                *id,
                self.projects
                    .iter()
                    .find(|p| p.id == *id)
                    .map(|p| p.name.clone()),
            )),
            Change::Complete(id, _) => Some(Change::Complete(*id, self.item(*id).done)),
            Change::Edit(id, ..) | Change::Scheduled(id, ..) => {
                let old = self.item(*id);
                Some(Change::Scheduled(
                    *id,
                    old.title.clone(),
                    old.placement(today_date()),
                    old.schedule,
                ))
            }
            _ => None,
        };
        self.busy = true;
        self.error = None;
        let db = self.db.clone();
        let next = match change {
            Change::Create(_, _, Some(parent)) => Some(Panel::Inspect(parent)),
            Change::Complete(..) if !matches!(self.panel, Some(Panel::Menu(_))) => self.panel,
            Change::Link(id, _) | Change::Assign(id, _) if !undoing && self.panel.is_some() => {
                Some(Panel::Inspect(id))
            }
            _ => None,
        };
        let new_board = match &change {
            Change::Project(id, Some(_)) => Some(*id),
            Change::Start(b, ..) if b.template.is_none() => Some(b.id),
            _ => None,
        };
        let job = cx
            .background_executor()
            .spawn(async move { store::commit(&db, change, schedule, project) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(store::Saved {
                        items,
                        projects,
                        created,
                        started,
                    }) => {
                        this.projects = projects;
                        if let Some(id) = new_board {
                            this.page = Page::Project(id)
                        }
                        if let Page::Project(id) = this.page
                            && !this
                                .projects
                                .iter()
                                .any(|p| p.id == id && !p.archived && p.template.is_none())
                        {
                            this.page = Page::Horizons
                        }

                        if undoing {
                            this.undo.pop();
                        } else if let Some((id, ids)) = started {
                            this.undo.push(Change::UndoStart(id, ids));
                        } else if let Some(back) = inverse {
                            if let (Change::Complete(id, false), Some(next)) = (&back, created) {
                                this.undo.push(Change::UndoOccurrence(*id, next));
                            } else {
                                this.undo.push(back);
                            }
                        } else if let Some(id) = created {
                            this.undo.push(Change::RemoveCreated(id));
                        }
                        this.captured = capture;
                        this.items = items;
                        this.panel = next;
                    }
                    Err(err) => this.error = Some(format!("Save failed: {err}")),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn tick(&self, item: &Item, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let (id, done) = (item.id, item.done);
        div()
            .id(("tick", id as u64))
            .cursor_pointer()
            .p_1()
            .rounded_md()
            .hover(move |s| s.bg(p.line))
            .child(
                div()
                    .size(px(17.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .border_1()
                    .border_color(if done { p.accent } else { p.muted })
                    .when(done, |s| {
                        s.bg(p.accent)
                            .text_color(p.paper)
                            .text_size(px(12.))
                            .child("✓")
                    }),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.write(Change::Complete(id, !done), cx)
            }))
    }
    fn row(&self, item: &Item, p: Palette, cx: &mut Context<Self>) -> Div {
        let (id, lane) = (item.id, item.lane);
        let (done, total) = item.progress;
        let current = lane.start(today_date());
        let selected = matches!(self.panel,Some(Panel::Inspect(i)|Panel::Edit(i)) if i==id);
        div()
            .flex()
            .items_start()
            .gap_1()
            .py_1()
            .px_1()
            .rounded_md()
            .when(selected, |s| s.bg(p.wash))
            .child(self.tick(item, p, cx))
            .child(
                div()
                    .id(("item", id as u64))
                    .flex_1()
                    .min_w_0()
                    .cursor_pointer()
                    .py(px(3.))
                    .rounded_md()
                    .hover(move |s| s.text_color(p.accent))
                    .child(
                        div()
                            .when(item.done, |s| s.line_through().text_color(p.muted))
                            .child(item.title.clone()),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, e: &MouseDownEvent, w, cx| {
                            this.open(Panel::Menu(id), lane, e.position, w, cx)
                        }),
                    )
                    .when(item.schedule != Schedule::default(), |s| {
                        s.child(
                            div()
                                .text_xs()
                                .text_color(p.accent)
                                .child(hours::summary(item.schedule)),
                        )
                    })
                    .when(self.panel.is_none() && self.page != Page::Calendar, |s| {
                        s.on_drag(
                            calendar::Dragged(id, item.title.clone()),
                            |drag, _, _, cx| cx.new(|_| drag.clone()),
                        )
                    })
                    .when(
                        (!self.page.is_planner() && item.period != current)
                            || (matches!(self.page, Page::Project(_)) && item.period.is_some()),
                        |s| {
                            s.child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted)
                                    .child(item.period.unwrap_or_else(today_date).to_string()),
                            )
                        },
                    )
                    .when_some(
                        item.project.filter(|id| {
                            !matches!(self.page, Page::Project(_))
                                && !self.project_name(*id).is_empty()
                        }),
                        |s, id| {
                            s.child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted)
                                    .truncate()
                                    .child(self.project_name(id).to_string()),
                            )
                        },
                    )
                    .when(total > 0, |s| {
                        s.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .mt_1()
                                .text_size(px(11.))
                                .text_color(p.muted)
                                .child(
                                    div().w(px(40.)).h(px(4.)).rounded_full().bg(p.line).child(
                                        div()
                                            .h_full()
                                            .rounded_full()
                                            .bg(p.accent)
                                            .w(relative(done as f32 / total as f32)),
                                    ),
                                )
                                .child(format!("{done} of {total}")),
                        )
                    })
                    .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                        this.open(Panel::Inspect(id), lane, e.position(), w, cx)
                    })),
            )
    }
    fn lane(&self, lane: Horizon, p: Palette, cx: &mut Context<Self>) -> Div {
        let today = lane == Horizon::Today;
        let date = self.periods[lane as usize];
        let place = Placement::new(lane, date);
        let earlier = self
            .items
            .iter()
            .filter(|i| i.lane == lane && !i.done && i.period < lane.start(today_date()))
            .count();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(200.))
            .h_full()
            .px_3()
            .pt_5()
            .border_r_1()
            .border_color(p.line)
            .when(today, |s| s.bg(p.today))
            .child(
                div()
                    .mx_2()
                    .pb_3()
                    .mb_2()
                    .border_b_1()
                    .border_color(p.line)
                    .child(
                        div()
                            .id(("lane-heading", lane as usize))
                            .when(
                                matches!(
                                    lane,
                                    Horizon::Today | Horizon::Week | Horizon::Month | Horizon::Year
                                ),
                                |s| {
                                    s.cursor_pointer()
                                        .hover(move |s| s.text_color(p.accent))
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            let page = match lane {
                                                Horizon::Today => Page::Hours,
                                                Horizon::Year => Page::Months,
                                                Horizon::Month => Page::Weeks,
                                                _ => Page::Days,
                                            };
                                            this.open_planner(page, date, w, cx)
                                        }))
                                },
                            )
                            .font_family("Georgia")
                            .text_size(px(26.))
                            .line_height(px(34.))
                            .when(today, |s| s.text_color(p.accent))
                            .child(if lane.start(date) == lane.start(today_date()) {
                                lane.title()
                            } else {
                                calendar::name(lane)
                            }),
                    )
                    .when(lane != Horizon::Lifetime, |s| {
                        s.child(self.period_controls(lane, p, cx))
                    })
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.muted)
                            .mt_1()
                            .child(lane.subtitle(date)),
                    ),
            )
            .child(
                div()
                    .id(("items", lane as usize))
                    .drag_over::<calendar::Dragged>(move |s, _, _, _| s.bg(p.wash))
                    .on_drop(cx.listener(move |this, d: &calendar::Dragged, _, cx| {
                        this.move_task(d.0, place, cx)
                    }))
                    .when(
                        earlier > 0 && lane.start(date) == lane.start(today_date()),
                        |s| {
                            s.child(
                                div()
                                    .id(("earlier", lane as usize))
                                    .text_xs()
                                    .text_color(p.accent)
                                    .cursor_pointer()
                                    .p_2()
                                    .child(format!("Review earlier ({earlier})"))
                                    .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                                        this.open(Panel::Earlier(lane), lane, e.position(), w, cx)
                                    })),
                            )
                        },
                    )
                    .flex_1()
                    .overflow_y_scroll()
                    .pb_4()
                    .children(
                        self.items
                            .iter()
                            .filter(|i| place.matches(i))
                            .map(|i| self.row(i, p, cx)),
                    )
                    .child(self.inline_add(place, lane as usize, p, cx)),
            )
    }
    fn popover(
        &self,
        panel: Panel,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut content = div()
            .id("popover")
            .max_h(window.viewport_size().height - px(24.))
            .overflow_y_scroll()
            .w(px(320.))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .bg(p.paper)
            .border_1()
            .border_color(p.line)
            .rounded_xl()
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if !this.busy {
                    this.panel = None;
                    cx.notify()
                }
            }));
        match panel {
            Panel::MoveCard(..)
            | Panel::ColumnMenu(..)
            | Panel::ColumnName(..)
            | Panel::Deadline(_)
            | Panel::RemoveColumn(..)
            | Panel::BoardMenu(_)
            | Panel::Menu(_)
            | Panel::Search(_)
            | Panel::Boards(_)
            | Panel::BoardName(_)
            | Panel::Rename(_)
            | Panel::ConfirmDelete(_)
            | Panel::ConfirmBoard(_)
            | Panel::ConfirmMove(_, _)
            | Panel::Pages => {
                content = content.child(self.actions_panel(panel, p, cx));
            }
            Panel::Earlier(lane) => {
                content = content.child("Earlier unfinished items").child(
                    div()
                        .id("earlier-list")
                        .max_h(px(260.))
                        .overflow_y_scroll()
                        .children(
                            self.items
                                .iter()
                                .filter(|i| {
                                    i.lane == lane && !i.done && i.period < lane.start(today_date())
                                })
                                .map(|i| self.row(i, p, cx)),
                        ),
                );
            }
            Panel::List(place) => {
                content = content
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child(place.lane.subtitle(place.date)),
                    )
                    .child(
                        div()
                            .id("all-items")
                            .max_h(px(240.))
                            .overflow_y_scroll()
                            .children(
                                self.items
                                    .iter()
                                    .filter(|i| place.matches(i))
                                    .map(|i| self.row(i, p, cx)),
                            ),
                    )
                    .child(
                        div()
                            .id("add-here")
                            .cursor_pointer()
                            .text_color(p.accent)
                            .child("＋ Add item")
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.add_at(place, this.position, w, cx)
                            })),
                    );
            }
            Panel::Inspect(id) => {
                let item = self.item(id);
                let lane = item.lane;
                let child = if lane == Horizon::Inbox {
                    lane
                } else {
                    Horizon::BOARD[(lane as usize).saturating_sub(1)]
                };
                if let Some(parent) = item.parent {
                    let parent = self.item(parent);
                    let (pid, pl) = (parent.id, parent.lane);
                    content = content.child(
                        div()
                            .id("parent")
                            .cursor_pointer()
                            .text_color(p.muted)
                            .text_xs()
                            .child(format!("↳ {}", parent.title))
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.open(Panel::Inspect(pid), pl, this.position, w, cx)
                            })),
                    );
                }
                content = content
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(17.))
                            .child(item.title.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.muted)
                            .child(self.item_details(item)),
                    )
                    .child(
                        div()
                            .id("children")
                            .max_h(px(150.))
                            .overflow_y_scroll()
                            .children(self.items.iter().filter(|i| i.parent == Some(id)).map(
                                |i| {
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .py_1()
                                        .child(self.tick(i, p, cx))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .when(i.done, |s| {
                                                    s.line_through().text_color(p.muted)
                                                })
                                                .child(i.title.clone()),
                                        )
                                        .child(div().text_xs().text_color(p.muted).child(
                                            i.lane.subtitle(i.period.unwrap_or_else(today_date)),
                                        ))
                                },
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .id("child")
                                    .cursor_pointer()
                                    .p_2()
                                    .rounded_md()
                                    .text_color(p.accent)
                                    .hover(move |s| s.bg(p.wash))
                                    .child(
                                        if matches!(
                                            lane,
                                            Horizon::Today | Horizon::Week | Horizon::Inbox
                                        ) {
                                            "＋ Add subtask"
                                        } else {
                                            "＋ Add subgoal"
                                        },
                                    )
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.open(Panel::New(Some(id)), child, this.position, w, cx)
                                    })),
                            )
                            .child(
                                div()
                                    .id("more-actions")
                                    .cursor_pointer()
                                    .p_2()
                                    .child("More…")
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.open(Panel::Menu(id), lane, this.position, w, cx)
                                    })),
                            )
                            .child(
                                div()
                                    .id("edit")
                                    .cursor_pointer()
                                    .p_2()
                                    .bg(p.wash)
                                    .rounded_md()
                                    .child("Edit")
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.open(Panel::Edit(id), lane, this.position, w, cx)
                                    })),
                            ),
                    );
            }
            Panel::New(_) | Panel::Edit(_) => {
                let title = match panel {
                    Panel::Edit(_) => "Edit item",
                    Panel::New(Some(id)) => {
                        if matches!(
                            self.item(id).lane,
                            Horizon::Today | Horizon::Week | Horizon::Inbox
                        ) {
                            "Add subtask"
                        } else {
                            "Add subgoal"
                        }
                    }
                    _ => "New item",
                };
                content =
                    content
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(Input::new(&self.input).disabled(self.busy))
                        .when(!self.expanded,|s|{
                            let mut label=calendar::name(self.lane).to_string();
                            if !self.lane.undated(){label.push_str(&format!(" · {}",self.date_input.read(cx).value()));}
                            let project=match panel {
                                Panel::New(Some(id))=>self.item(id).project,
                                _=>if let Page::Project(id)=self.page{Some(id)}else{None},
                            };
                            if let Some(id)=project {label.push_str(&format!(" · {}",self.project_name(id)));}
                            s.child(div().id("expand").cursor_pointer().rounded_md().bg(p.wash).p_2().text_xs().text_color(p.accent).flex().gap_2().child(div().flex_1().min_w_0().truncate().child(label)).child("Plan… ▾")
                            .on_click(cx.listener(|this,_,_,cx|{this.expanded=true;cx.notify()})))
                        })
                        .when(self.expanded,|s|s.child(div().text_xs().text_color(p.muted).child("Plan for"))
                        .child(div().flex().flex_wrap().gap_1().children(
                            Horizon::ALL.into_iter().map(|lane| {
                                div()
                                    .id(("choice", lane as usize))
                                    .px_1().py_2()
                                    .rounded_md()
                                    .cursor_pointer()
                                    .text_size(px(12.))
                                    .bg(p.wash)
                                    .when(self.lane == lane, |s| s.bg(p.ink).text_color(p.paper))
                                    .child(calendar::name(lane))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.lane = lane;
                                        cx.notify()
                                    }))
                            }),
                        ))
                        .when(!self.lane.undated(), |s| s.child(self.date_editor(p, cx)))
                        .when(matches!(panel,Panel::Edit(id) if self.lane!=Horizon::Today && self.item(id).schedule!=Schedule::default()),|s|s.child(div().text_xs().text_color(p.accent).child("Moving off a day clears the time and repeat rule.")))
                        .when(self.lane == Horizon::Today, |s| {
                            s.child(self.schedule_editor(p, cx))
                        }))
                        .when_some(self.error.clone(), |s, e| {
                            s.child(div().text_color(p.accent).text_xs().child(e))
                        })
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .child(
                                    div()
                                        .id("cancel")
                                        .cursor_pointer()
                                        .p_2()
                                        .child("Cancel")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if !this.busy {
                                                this.panel = None;
                                                cx.notify()
                                            }
                                        })),
                                )
                                .child(
                                    div()
                                        .id("save")
                                        .cursor_pointer()
                                        .px_4()
                                        .py_2()
                                        .rounded_md()
                                        .bg(p.ink)
                                        .text_color(p.paper)
                                        .child("Save")
                                        .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                                ),
                        );
            }
        }
        let mut at = if matches!(panel, Panel::ConfirmMove(..)) {
            point(
                window.viewport_size().width / 2. - px(170.),
                window.viewport_size().height / 2. - px(60.),
            )
        } else {
            self.position
        };
        at.x += if at.x + px(340.) > window.viewport_size().width {
            px(-330.)
        } else {
            px(10.)
        };
        at.y -= px(20.);
        deferred(
            anchored()
                .position(at)
                .snap_to_window_with_margin(px(10.))
                .child(content),
        )
        .with_priority(1)
    }
}

impl Render for Board {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let p = Palette::new(dark);
        let day = today_date();
        if self.last_day != day {
            for date in self
                .periods
                .iter_mut()
                .chain(std::iter::once(&mut self.selected))
            {
                if *date == self.last_day {
                    *date = day
                }
            }
            self.last_day = day;
        }
        if let Some(saved) = self.captured.take()
            && self.capture.read(cx).value().trim() == saved
        {
            self.capture
                .update(cx, |field, cx| field.set_value("", window, cx));
        }
        let target = match self.page {
            Page::Project(id) => Some((self.page, Horizon::Inbox, None, self.active_column(id))),
            Page::Inbox => Some((self.page, Horizon::Inbox, None, None)),
            page => self
                .inline
                .filter(|(active, _)| *active == page)
                .map(|(_, place)| (page, place.lane, place.lane.start(place.date), None)),
        };
        if target != self.capture_key {
            let text = self.capture.read(cx).value().to_string();
            if let Some(old) = self.capture_key
                && !text.is_empty()
            {
                self.drafts.insert(old, text);
            }
            let draft = target
                .and_then(|k| self.drafts.remove(&k))
                .unwrap_or_default();
            self.capture
                .update(cx, |field, cx| field.set_value(draft, window, cx));
            self.capture_key = target;
        }
        if self.panel.is_none()
            && !self.focus.is_focused(window)
            && !self.capture.read(cx).focus_handle(cx).is_focused(window)
        {
            self.focus.focus(window, cx);
        }

        let now = day;
        let today = self
            .items
            .iter()
            .filter(|i| Placement::new(Horizon::Today, now).matches(i));
        let summary = format!(
            "{} of {} done today",
            today.clone().filter(|i| i.done).count(),
            today.count()
        );
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::keys))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.paper)
            .text_color(p.ink)
            .text_size(px(14.))
            .line_height(px(20.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .px(if window.viewport_size().width < px(580.) {
                        px(8.)
                    } else {
                        px(20.)
                    })
                    .py_3()
                    .gap_2()
                    .child(self.navigation(p, window, cx))
                    .when(
                        self.sidebar && window.viewport_size().width >= px(1120.),
                        |s| {
                            s.child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(20.))
                                    .child(self.page.title()),
                            )
                        },
                    )
                    .when(self.demo && window.viewport_size().width > px(710.), |s| {
                        s.child(div().text_xs().text_color(p.muted).child("Demo"))
                    })
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("find")
                            .cursor_pointer()
                            .text_color(p.muted)
                            .p_1()
                            .child("Search")
                            .on_click(cx.listener(|this, e: &ClickEvent, w, cx| {
                                this.open(Panel::Search(None), Horizon::Inbox, e.position(), w, cx)
                            })),
                    )
                    .child(
                        div()
                            .id("undo")
                            .cursor_pointer()
                            .text_color(p.muted)
                            .when(self.undo.is_empty(), |s| s.opacity(0.45))
                            .px_2()
                            .child("Undo")
                            .on_click(cx.listener(|this, _, _, cx| this.undo_last(cx))),
                    )
                    .child(
                        div()
                            .id("new")
                            .bg(p.wash)
                            .text_color(p.accent)
                            .rounded_md()
                            .px_3()
                            .py_2()
                            .hover(move |s| s.bg(p.line))
                            .child(if window.viewport_size().width < px(710.) {
                                "＋"
                            } else {
                                "＋ New item"
                            })
                            .on_click(cx.listener(|this, e: &ClickEvent, w, cx| {
                                this.new_item(e.position(), w, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(
                        self.sidebar && window.viewport_size().width >= px(1120.),
                        |s| s.child(self.sidebar(p, cx)),
                    )
                    .map(|s| {
                        if let Page::Project(id) = self.page {
                            s.child(self.project_page(id, p, window, cx))
                        } else if self.page == Page::Hours {
                            s.child(self.hours_page(p, window, cx))
                        } else if self.page == Page::Inbox {
                            s.child(self.inbox_page(p, window, cx))
                        } else if self.page == Page::Months {
                            s.child(self.months_page(p, window, cx))
                        } else if self.page.is_planner() {
                            s.child(self.planner_page(p, window, cx))
                        } else if self.page == Page::Calendar {
                            s.child(self.calendar_page(p, window, cx))
                        } else {
                            s.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        img(self.sky.clone())
                                            .w_full()
                                            .h(px(108.))
                                            .flex_shrink_0()
                                            .object_fit(ObjectFit::Fill),
                                    )
                                    .child(
                                        div()
                                            .id("board")
                                            .flex()
                                            .flex_1()
                                            .min_h_0()
                                            .overflow_x_scroll()
                                            .children(
                                                Horizon::BOARD
                                                    .into_iter()
                                                    .map(|lane| self.lane(lane, p, cx)),
                                            ),
                                    ),
                            )
                        }
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_5()
                    .py_3()
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .border_t_1()
                    .border_color(p.line)
                    .child(summary)
                    .child(self.error.clone().unwrap_or_else(|| {
                        if self.busy {
                            "Saving…".into()
                        } else {
                            "Saved locally".into()
                        }
                    })),
            )
            .when_some(self.panel, |s, panel| {
                if matches!(panel, Panel::BoardName(None)) {
                    s.child(self.chooser(p, window, cx))
                } else {
                    s.child(self.popover(panel, p, window, cx))
                }
            })
    }
}
