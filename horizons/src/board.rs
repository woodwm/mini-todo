use crate::application::{Commands, PreparedCommand};
use crate::domain::{Change, Horizon, Item, Placement, Project, Repeat, Schedule};
use crate::store;
use chrono::{Datelike, Duration, Local, Months, NaiveDate};
#[path = "actions.rs"]
mod actions;
#[path = "agenda.rs"]
mod agenda;
#[path = "calendar.rs"]
mod calendar;
#[cfg(target_os = "macos")]
#[path = "capture.rs"]
pub(crate) mod capture;
#[path = "days.rs"]
mod days;
#[path = "details.rs"]
mod details;
#[path = "email_drop.rs"]
mod email_drop;
#[path = "hours.rs"]
mod hours;
#[path = "inbox.rs"]
mod inbox;
#[path = "planning.rs"]
mod planning;
#[path = "selection.rs"]
mod selection;
#[path = "settings.rs"]
mod settings;
use email_drop::{Destination, EmailDrop};
#[path = "kanban.rs"]
mod kanban;
#[path = "months.rs"]
mod months;
#[path = "navigation.rs"]
mod navigation;
#[path = "templates.rs"]
mod templates;
pub(crate) use templates::seed_board_demo;
#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[path = "undo.rs"]
mod undo;
#[path = "weeks.rs"]
mod weeks;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Page {
    Trash,
    Settings,
    Today,
    Upcoming,
    Completed,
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
    const PRIMARY: [Self; 3] = [Self::Inbox, Self::Horizons, Self::Calendar];
    const CALENDAR: [Self; 5] = [
        Self::Hours,
        Self::Days,
        Self::Weeks,
        Self::Months,
        Self::Upcoming,
    ];
    const UTILITIES: [Self; 2] = [Self::Completed, Self::Settings];

    fn parent(self) -> Self {
        match self {
            Self::Today => Self::Horizons,
            Self::Trash => Self::Settings,
            page if Self::CALENDAR.contains(&page) => Self::Calendar,
            page => page,
        }
    }
    fn is_planner(self) -> bool {
        matches!(self, Self::Days | Self::Weeks | Self::Months)
    }
    fn title(self) -> &'static str {
        match self {
            Self::Inbox => "Inbox",
            Self::Today => "Today focus",
            Self::Upcoming => "Agenda",
            Self::Completed => "Completed",
            Self::Trash => "Trash",
            Self::Settings => "Settings",
            Self::Horizons => "Horizons",
            Self::Calendar => "Calendar",
            Self::Days => "Week",
            Self::Weeks => "Month",
            Self::Months => "Year",
            Self::Hours => "Day",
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
    field_hover: Rgba,
    field_active: Rgba,
    field_border: Rgba,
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
            field_hover: color(0xfaf9f6, 0x242529),
            field_active: color(0xf8f7f4, 0x2b2b2d),
            field_border: color(0xd8d3ca, 0x565450),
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

#[path = "editor.rs"]
mod editor;
use editor::{Field, TaskEditor};

struct ResizeDetails;
impl Render for ResizeDetails {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
enum Panel {
    BatchSchedule,
    BatchTag(Entity<InputState>),
    BatchDelete,
    RestoreBackup(std::path::PathBuf),
    When(i64, editor::Plan),
    Browse(Horizon),
    Menu(i64),
    BoardMenu(i64),
    MoveCard(i64, i64),
    ColumnMenu(i64, i64),
    Field(Field, Entity<InputState>),
    RemoveColumn(i64, i64),
    Search(Option<i64>, Entity<InputState>),
    Boards(Option<i64>),
    NewBoard(Entity<InputState>, templates::Draft),
    ConfirmDelete(i64),
    ConfirmBoard(i64),
    ConfirmMove(i64, Placement),
    Pages,
    Earlier(Horizon),
    List(Placement),
    Inspect(i64, Option<Box<details::Editor>>),
    Task(TaskEditor),
}

type CaptureKey = (Page, Horizon, Option<NaiveDate>, Option<i64>);
pub struct Board {
    saved_searches: Vec<String>,
    selection: selection::Selection,
    guide: bool,
    tools: settings::Tools,
    db: Arc<Database>,
    items: Vec<Item>,
    projects: Vec<Project>,
    lists: std::collections::HashSet<i64>,
    adding_card: Option<(i64, i64)>,
    inline: Option<(Page, Placement)>,
    capture_key: Option<CaptureKey>,
    drafts: std::collections::HashMap<CaptureKey, String>,
    timeline: ScrollHandle,
    demo: bool,
    sky: Arc<RenderImage>,
    panel: Option<Panel>,
    // Preserve the compact editor (including its inputs and scroll position)
    // while a task property is being edited.
    inspector: Option<Panel>,
    picker: Option<NaiveDate>,
    move_notice: Option<(i64, Task<()>)>,
    details_width: f32,
    full: Option<(i64, details::Editor)>,
    position: Point<Pixels>,
    page: Page,
    capture: Entity<InputState>,
    captured: Option<String>,
    show_completed: bool,
    sidebar: bool,
    calendar_expanded: bool,
    selected: NaiveDate,
    agenda: ScrollHandle,
    month_scroll: ScrollHandle,
    periods: [NaiveDate; 5],
    last_day: NaiveDate,
    focus: FocusHandle,
    commands: Commands,
    #[cfg(target_os = "macos")]
    pub(crate) promised_email: Option<crate::promises::Delivery>,
    busy: bool,
    pub(crate) error: Option<String>,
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
        gpui_kit::component::theme::Theme::update(cx, |theme| {
            theme.colors.caret = Palette::new(theme.mode.is_dark()).accent.into();
        });
        let capture = cx.new(|cx| InputState::new(window, cx).placeholder("Add a task or idea…"));
        cx.subscribe_in(&capture, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.capture_item(cx)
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
                        board.daily_backup(cx);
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
        let startup = store::recovery::preference(&db, "startup");
        let mut board = Self {
            calendar_expanded: true,
            saved_searches: vec![],
            selection: Default::default(),
            guide: false,
            tools: Default::default(),
            db,
            projects,
            lists: Default::default(),
            adding_card: None,
            inline: None,
            capture_key: None,
            drafts: Default::default(),
            timeline: ScrollHandle::new(),
            page: if let Some(id) = demo_board {
                Page::Project(id)
            } else if std::env::args().any(|a| a == "--settings") {
                Page::Settings
            } else if std::env::args().any(|a| a == "--trash") {
                Page::Trash
            } else if std::env::args().any(|a| a == "--today") {
                Page::Today
            } else if std::env::args().any(|a| a == "--upcoming") {
                Page::Upcoming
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
                match startup.as_deref() {
                    Some("Today") => Page::Today,
                    Some("Inbox") => Page::Inbox,
                    _ => Page::Horizons,
                }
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
            focus,
            commands: Commands::default(),
            items,
            demo,
            sky: landscape(),
            panel: None,
            inspector: None,
            picker: None,
            move_notice: None,
            details_width: 440.,
            full: None,
            position: point(px(0.), px(0.)),
            #[cfg(target_os = "macos")]
            promised_email: None,
            busy: false,
            error: None,
        };
        #[cfg(feature = "preview")]
        if demo && std::env::args().any(|a| a == "--review") {
            board.page = Page::Today;
            board.selection.page = Some(Page::Today);
            board.selection.review = true;
        }
        #[cfg(feature = "preview")]
        if demo && std::env::args().any(|a| a == "--find") {
            board.search(None, point(px(80.), px(80.)), window, cx);
        }
        board.load_profile_preferences();
        if matches!(board.page, Page::Settings | Page::Trash) {
            board.refresh_tools();
        }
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
            Page::Inbox | Page::Project(_) | Page::Settings | Page::Trash => Horizon::Inbox,
            Page::Weeks => Horizon::Week,
            Page::Months => Horizon::Month,
            _ => Horizon::Today,
        };
        let date = if self.page == Page::Upcoming {
            today_date() + Duration::days(1)
        } else if lane.undated() || matches!(self.page, Page::Today | Page::Completed) {
            today_date()
        } else if matches!(self.page, Page::Calendar | Page::Hours) || self.page.is_planner() {
            self.selected
        } else {
            self.periods[lane as usize]
        };
        self.add_at(Placement::new(lane, date), at, w, cx)
    }
    fn open(&mut self, panel: Panel, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.busy || !self.flush_document(cx) {
            return;
        }
        if let Some((_, d)) = &mut self.full {
            d.refresh_title = true;
        }
        if let Some(Panel::Inspect(id, Some(_))) = &self.panel
            && matches!(&panel, Panel::When(target,_) | Panel::Boards(Some(target))
                | Panel::Field(Field::Deadline(target), _) if target == id)
        {
            self.inspector = self.panel.take();
        }
        self.position = at;
        self.error = None;
        self.picker = None;
        self.panel = Some(panel);
        self.inline = None;
        cx.notify()
    }
    fn create_task(
        &mut self,
        title: String,
        place: Placement,
        parent: Option<i64>,
        schedule: Schedule,
        cx: &mut Context<Self>,
    ) {
        let project = if let Some(id) = parent {
            let item = self.item(id);
            item.project.map(|board| (board, item.column))
        } else if let Page::Project(id) = self.page {
            let column = if self.panel.is_none() {
                self.active_column(id)
            } else {
                None
            };
            Some((id, column))
        } else {
            None
        };
        self.write(
            Change::Create {
                title,
                place,
                parent,
                schedule,
                project,
            },
            cx,
        )
    }

    fn write(&mut self, change: Change, cx: &mut Context<Self>) {
        if !self.busy && self.flush_document(cx) {
            self.submit(change, None, cx);
        }
    }

    fn submit(
        &mut self,
        change: Change,
        on_capture: Option<fn(Option<&str>)>,
        cx: &mut Context<Self>,
    ) {
        let command = PreparedCommand::new(change, &self.items, &self.projects, today_date());
        self.dispatch(command, on_capture, cx);
    }

    fn undo_last(&mut self, cx: &mut Context<Self>) {
        if !self.busy
            && self.panel.is_none()
            && let Some(command) = self.commands.undo()
        {
            self.dispatch(command, None, cx);
        }
    }

    fn dispatch(
        &mut self,
        command: PreparedCommand,
        on_capture: Option<fn(Option<&str>)>,
        cx: &mut Context<Self>,
    ) {
        let change = command.change();
        let moved = match change {
            Change::Edit(id, _, place, _)
                if !command.is_undo()
                    && self.page == Page::Horizons
                    && !place.matches(self.item(*id))
                    && (place.lane == Horizon::Inbox
                        || place.lane.start(place.date)
                            != place.lane.start(self.periods[place.lane as usize])) =>
            {
                Some(*id)
            }
            _ => None,
        };
        let capture = match change {
            Change::Create {
                title,
                parent: None,
                ..
            } if self.panel.is_none() => Some(title.clone()),
            _ => None,
        };
        self.busy = true;
        if on_capture.is_none() {
            self.error = None;
        }
        let db = self.db.clone();
        let keep_panel =
            matches!(change, Change::Complete(..)) && !matches!(self.panel, Some(Panel::Menu(_)));
        let next = match change {
            Change::Create {
                parent: Some(parent),
                ..
            } => Some(Panel::Inspect(*parent, None)),
            Change::Link(id, _) | Change::Assign(id, _) if self.panel.is_some() => {
                Some(Panel::Inspect(*id, None))
            }
            _ => None,
        };
        let new_board = match change {
            Change::Project(id, Some(_)) => Some(*id),
            Change::Start(b, ..) if b.template.is_none() => Some(b.id),
            _ => None,
        };
        let job = cx
            .background_executor()
            .spawn(async move { command.execute(&db) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(committed) => {
                        this.commands
                            .apply(committed, &mut this.items, &mut this.projects);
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

                        if on_capture.is_none() {
                            this.captured = capture;
                        }
                        this.move_notice = moved.map(|id| {
                            let timer = cx
                                .background_executor()
                                .timer(std::time::Duration::from_secs(6));
                            (
                                id,
                                cx.spawn(async move |this, cx| {
                                    timer.await;
                                    let _ = this.update(cx, |b, cx| {
                                        b.move_notice = None;
                                        cx.notify()
                                    });
                                }),
                            )
                        });
                        if on_capture.is_none() {
                            this.selection.ids.clear();
                        }
                        if this.page == Page::Trash {
                            this.refresh_tools();
                        }
                        if let Some((id, _)) = &this.full
                            && !this.items.iter().any(|i| i.id == *id)
                        {
                            this.full = None;
                        }
                        if let Some(finish) = on_capture {
                            finish(None);
                        } else if !keep_panel {
                            this.panel = next;
                        }
                    }
                    Err(err) => {
                        let message = format!("Save failed: {err}");
                        if let Some(finish) = on_capture {
                            finish(Some(&message));
                        } else {
                            this.error = Some(message);
                        }
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn view_moved(&mut self, id: i64, cx: &mut Context<Self>) {
        let item = self.item(id);
        if item.lane == Horizon::Inbox {
            self.page = Page::Inbox;
        } else if let Some(date) = item.period {
            self.periods[item.lane as usize] = date;
        }
        self.move_notice = None;
        self.open(Panel::Inspect(id, None), self.position, cx)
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
        let selected = matches!(self.panel, Some(Panel::Inspect(i, _)) if i == id);
        div()
            .flex()
            .items_start()
            .gap_1()
            .py_1()
            .px_1()
            .rounded_md()
            .when(selected, |s| s.bg(p.wash))
            .when(
                !item.done
                    && matches!(
                        self.page,
                        Page::Today
                            | Page::Upcoming
                            | Page::Inbox
                            | Page::Project(_)
                            | Page::Horizons
                    ),
                |el| el.child(self.row_tools(item, p, cx)),
            )
            .child(self.tick(item, p, cx))
            .child(
                div()
                    .id(("item", id as u64))
                    .map(|el| self.sort_target(el, id, p, cx))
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
                        cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            this.open(Panel::Menu(id), e.position, cx)
                        }),
                    )
                    .when_some(item.deadline, |s, day| {
                        s.child(
                            div()
                                .text_xs()
                                .text_color(if day <= today_date() {
                                    p.accent
                                } else {
                                    p.muted
                                })
                                .child(day.format("Due %-d %b").to_string()),
                        )
                    })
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
                        (!self.page.is_planner()
                            && item.period != current
                            && !(self.page == Page::Upcoming
                                && item.lane == Horizon::Today
                                && item
                                    .deadline
                                    .is_none_or(|deadline| item.period <= Some(deadline))))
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
                    .when_some(
                        item.parent.filter(|_| self.selection.review),
                        |s, parent| {
                            s.child(
                                div()
                                    .id(("goal", id as u64))
                                    .text_xs()
                                    .text_color(p.accent)
                                    .truncate()
                                    .child(format!("↗ {}", self.item(parent).title))
                                    .on_click(cx.listener(move |b, e: &ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        b.open(Panel::Inspect(parent, None), e.position(), cx)
                                    })),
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
                        let mods = e.modifiers();
                        if (mods.platform || mods.control || mods.shift)
                            && this.select_row(id, mods.shift, w, cx)
                        {
                            return;
                        }
                        this.selection.ids.clear();
                        this.open(Panel::Inspect(id, None), e.position(), cx)
                    })),
            )
    }
    fn lane(&self, lane: Horizon, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let today = lane == Horizon::Today;
        let date = self.periods[lane as usize];
        let place = Placement::new(lane, date);
        let current_day = today && date == today_date();
        let inbox_count = if current_day { self.inbox_count() } else { 0 };
        let earlier = self
            .items
            .iter()
            .filter(|i| i.lane == lane && !i.done && i.period < lane.start(today_date()))
            .count();
        div()
            .id(("email-lane", lane as usize))
            .email_drop(Destination::At(place), p, cx)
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
                            .child(calendar::relative_title(lane, date, today_date())),
                    )
                    .when(lane != Horizon::Lifetime, |s| {
                        s.child(self.period_controls(lane, p, cx))
                    })
                    .when(lane == Horizon::Lifetime, |s| {
                        s.child(div().text_xs().text_color(p.muted).mt_1().child("Anytime"))
                    }),
            )
            .child(
                div()
                    .id(("items", lane as usize))
                    .drag_over::<calendar::Dragged>(move |s, _, _, _| s.bg(p.wash))
                    .on_drop(cx.listener(move |this, d: &calendar::Dragged, _, cx| {
                        this.move_task(d.0, place, cx)
                    }))
                    .when(current_day, |s| {
                        let overdue = self
                            .items
                            .iter()
                            .filter(|i| !i.done && agenda::next_date(i).is_some_and(|d| d < date))
                            .count();
                        s.child(
                            div()
                                .flex()
                                .items_center()
                                .flex_wrap()
                                .justify_between()
                                .text_xs()
                                .mb_1()
                                .child(
                                    self.action("Expand Today ↗", p, cx, Self::view_today)
                                        .text_color(p.accent),
                                )
                                .when(overdue > 0, |s| {
                                    s.child(
                                        div()
                                            .text_color(p.muted)
                                            .child(format!("{overdue} overdue")),
                                    )
                                }),
                        )
                    })
                    .when(
                        !today && earlier > 0 && lane.start(date) == lane.start(today_date()),
                        |s| {
                            s.child(
                                div()
                                    .id(("earlier", lane as usize))
                                    .text_xs()
                                    .text_color(p.accent)
                                    .cursor_pointer()
                                    .p_2()
                                    .child(format!("Review earlier ({earlier})"))
                                    .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                                        this.open(Panel::Earlier(lane), e.position(), cx)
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
                    .child(self.inline_add(place, lane as usize, p, cx))
                    .when(inbox_count > 0, |s| {
                        s.child(
                            div()
                                .id("review-inbox")
                                .cursor_pointer()
                                .p_2()
                                .text_xs()
                                .text_color(p.accent)
                                .rounded_md()
                                .hover(move |s| s.bg(p.wash))
                                .child(format!("Plan from Inbox ({inbox_count})"))
                                .on_click(cx.listener(|this, _, w, cx| this.open_inbox(w, cx))),
                        )
                    }),
            )
    }
    fn popover(
        &self,
        panel: &Panel,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let details = matches!(panel, Panel::Inspect(..));
        let max_width = (f32::from(window.viewport_size().width) - 28.).min(780.);
        let width = if details {
            self.details_width.min(max_width)
        } else if matches!(panel, Panel::Search(..)) {
            max_width.min(440.)
        } else if matches!(panel, Panel::Task(_) | Panel::When(..)) {
            max_width.min(380.)
        } else {
            320.
        };
        let underneath = details && self.inspector.is_some();
        let mut content = div()
            .id(if details { "task-inspector" } else { "popover" })
            .max_h(window.viewport_size().height - px(24.))
            .overflow_y_scroll()
            .w(px(width))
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
            .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                if !underneath && !this.busy && this.flush_document(cx) {
                    this.panel = None;
                    cx.notify()
                }
            }));
        match *panel {
            Panel::MoveCard(..)
            | Panel::ColumnMenu(..)
            | Panel::Field(..)
            | Panel::RemoveColumn(..)
            | Panel::BoardMenu(_)
            | Panel::Menu(_)
            | Panel::Search(..)
            | Panel::Boards(_)
            | Panel::ConfirmDelete(_)
            | Panel::ConfirmBoard(_)
            | Panel::ConfirmMove(_, _)
            | Panel::Pages => {
                content = content.child(self.actions_panel(panel, p, cx));
            }
            Panel::BatchSchedule => {
                content = content
                    .child("Choose a day for selected tasks")
                    .child(self.picker(None, p, cx))
            }
            Panel::BatchDelete => {
                content = content
                    .child(format!("Move {} tasks to Trash?", self.selection.ids.len()))
                    .child(
                        self.action("Move to Trash", p, cx, |b, _, cx| {
                            b.batch(|i| Some(Change::Delete(i.id)), cx)
                        })
                        .text_color(p.accent),
                    )
                    .child(self.action("Cancel", p, cx, |b, _, cx| {
                        b.panel = None;
                        cx.notify()
                    }))
            }
            Panel::BatchTag(ref input) => {
                content = content
                    .child("Add tags to selected tasks")
                    .child(Input::new(input))
                    .child(self.action("Apply tags", p, cx, |b, _, cx| b.apply_tags(cx)))
            }
            Panel::RestoreBackup(ref file) => {
                content = content.child(self.confirm_restore(file, p, cx))
            }
            Panel::When(id, ref plan) => {
                content = content
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("When"))
                    .child(self.plan_editor(plan, p, cx))
                    .when(
                        plan.lane != Horizon::Today
                            && self.item(id).schedule != Schedule::default(),
                        |s| {
                            s.child(
                                div().text_xs().text_color(p.accent).child(
                                    "Applying this change removes the time and repeat rule.",
                                ),
                            )
                        },
                    )
                    .when_some(self.error.clone(), |s, e| {
                        s.child(div().text_color(p.accent).text_xs().child(e))
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .items_center()
                            .gap_2()
                            .child(self.action("Cancel", p, cx, |b, w, cx| b.cancel_plan(w, cx)))
                            .child(
                                div()
                                    .id("apply-plan")
                                    .rounded_md()
                                    .cursor_pointer()
                                    .px_4()
                                    .py_1()
                                    .bg(p.ink)
                                    .text_color(p.paper)
                                    .hover(move |s| s.bg(p.accent))
                                    .child("Apply")
                                    .on_click(cx.listener(|b, _, _, cx| b.save(cx))),
                            ),
                    );
            }
            Panel::Browse(lane) => {
                content = content
                    .child(format!("Show {}", calendar::name(lane).to_lowercase()))
                    .child(self.picker(Some(self.periods[lane as usize]), p, cx));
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
            Panel::NewBoard(..) => unreachable!("board chooser renders separately"),
            Panel::Inspect(_, None) => unreachable!("details are prepared before rendering"),
            Panel::Inspect(id, Some(ref editor)) => {
                let item = self.item(id);
                let lane = item.lane;
                if let Some(parent) = item.parent {
                    let parent = self.item(parent);
                    let pid = parent.id;
                    content = content.child(
                        div()
                            .id("parent")
                            .cursor_pointer()
                            .text_color(p.muted)
                            .text_xs()
                            .child(format!("↳ {}", parent.title))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.details_changed(cx) {
                                    this.open(Panel::Inspect(pid, None), this.position, cx)
                                }
                            })),
                    );
                }
                content = content.child(self.detail_fields(editor, item, p, cx));
                if !self.details_changed(cx) {
                    content = content
                        .when(item.progress.1 > 0, |s| {
                            s.child(
                                div()
                                    .id("children")
                                    .flex_shrink_0()
                                    .max_h(px(150.))
                                    .overflow_y_scroll()
                                    .children(
                                        self.items.iter().filter(|i| i.parent == Some(id)).map(
                                            |i| {
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .py_1()
                                                    .child(self.tick(i, p, cx))
                                                    .child(
                                                        div()
                                                            .id(("inspect-child", i.id as u64))
                                                            .cursor_pointer()
                                                            .hover(move |s| s.text_color(p.accent))
                                                            .on_click(cx.listener({
                                                                let child = i.id;
                                                                move |b, _, _, cx| {
                                                                    b.open(
                                                                        Panel::Inspect(child, None),
                                                                        b.position,
                                                                        cx,
                                                                    )
                                                                }
                                                            }))
                                                            .flex_1()
                                                            .min_w_0()
                                                            .when(i.done, |s| {
                                                                s.line_through().text_color(p.muted)
                                                            })
                                                            .child(i.title.clone()),
                                                    )
                                                    .child(
                                                        div().text_xs().text_color(p.muted).child(
                                                            i.lane.subtitle(
                                                                i.period.unwrap_or_else(today_date),
                                                            ),
                                                        ),
                                                    )
                                            },
                                        ),
                                    ),
                            )
                        })
                        .child(
                            div().flex().items_center().justify_between().child(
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
                                    .on_click(
                                        cx.listener(move |this, _, w, cx| {
                                            this.add_child(id, w, cx)
                                        }),
                                    ),
                            ),
                        );
                }
            }
            Panel::Task(ref task) => {
                let title = match task.parent {
                    Some(id) => {
                        if matches!(
                            self.item(id).lane,
                            Horizon::Today | Horizon::Week | Horizon::Inbox
                        ) {
                            "Add subtask"
                        } else {
                            "Add subgoal"
                        }
                    }
                    _ => "New task",
                };
                content = content
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(Input::new(&task.title).disabled(self.busy))
                    .child(self.task_plan(task, p, cx))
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
        if !details && self.inspector.is_some() {
            // Keep the task visible beside the picker. On compact windows
            // the anchored element clamps to the available viewport.
            at.x =
                window.viewport_size().width - px(self.details_width.min(max_width) + width + 20.);
        } else if at.x + px(width + 20.) > window.viewport_size().width {
            at.x -= px(width + 10.);
        } else {
            at.x += px(10.);
        }
        at.y -= px(20.);

        if details {
            at = point(window.viewport_size().width - px(width + 10.), px(10.));
            content = content
                .h(window.viewport_size().height - px(20.))
                .relative()
                .child(
                    div()
                        .id("resize-details")
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(9.))
                        .cursor(CursorStyle::ResizeLeftRight)
                        .hover(move |s| s.bg(p.line))
                        .on_drag(ResizeDetails, |_, _, _, cx| cx.new(|_| ResizeDetails))
                        .on_drag_move::<ResizeDetails>(cx.listener(
                            move |b, event: &DragMoveEvent<ResizeDetails>, window, cx| {
                                b.details_width = (f32::from(
                                    window.viewport_size().width - event.event.position.x,
                                ) - 10.)
                                    .clamp(380., max_width.max(380.));
                                cx.notify();
                            },
                        )),
                );
        }
        deferred(
            anchored()
                .position(at)
                .snap_to_window_with_margin(px(10.))
                .child(content),
        )
        .with_priority(if details { 1 } else { 3 })
    }
}

impl Render for Board {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.selection.page != Some(self.page) {
            self.selection = selection::Selection {
                page: Some(self.page),
                ..Default::default()
            };
        }
        self.prepare_details(window, cx);
        if self.inspector.is_some()
            && !matches!(self.panel, Some(Panel::Field(..) | Panel::When(..)))
        {
            self.focus.focus(window, cx);
        }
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
            Page::Today => Some((self.page, Horizon::Today, Some(day), None)),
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
        if self.full.is_none()
            && self.panel.is_none()
            && !self.focus.is_focused(window)
            && !self.capture.read(cx).focus_handle(cx).is_focused(window)
        {
            self.focus.focus(window, cx);
        }

        let sidebar_visible = self.sidebar && window.viewport_size().width >= px(1120.);
        let summary = if self.page == Page::Inbox {
            match self.inbox_count() {
                1 => "1 unplanned task".to_owned(),
                n => format!("{n} unplanned tasks"),
            }
        } else {
            let today = self.items.iter().filter(|i| agenda::counts_today(i, day));
            format!(
                "{} of {} done today",
                today.clone().filter(|i| i.done).count(),
                today.count()
            )
        };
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
                    .when(!sidebar_visible, |s| s.child(self.search_button(p, cx)))
                    .child(
                        div()
                            .id("undo")
                            .tooltip(planning::hint("Undo last change · ⌘Z"))
                            .py_1()
                            .rounded_md()
                            .when(self.commands.can_undo(), |s| s.hover(move |s| s.bg(p.wash)))
                            .cursor_pointer()
                            .text_color(p.muted)
                            .when(!self.commands.can_undo(), |s| s.opacity(0.45))
                            .px_2()
                            .child("Undo")
                            .on_click(cx.listener(|this, _, _, cx| this.undo_last(cx))),
                    )
                    .when(!sidebar_visible, |s| {
                        s.child(self.new_button(window.viewport_size().width < px(710.), p, cx))
                    }),
            )
            .when(
                !self.selection.ids.is_empty() && self.panel.is_none(),
                |s| s.child(self.batch_bar(p, cx)),
            )
            .when(self.selection.help, |s| s.child(self.shortcut_help(p, cx)))
            .when(self.guide && self.panel.is_none() && !self.busy, |s| {
                s.child(self.start_guide(p, cx))
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(
                        self.sidebar && window.viewport_size().width >= px(1120.),
                        |s| s.child(self.sidebar(p, cx)),
                    )
                    .child(div().flex().flex_col().flex_1().min_w_0().min_h_0().child(
                        div().flex().flex_1().min_h_0().min_w_0().map(|s| {
                            if matches!(self.page, Page::Today | Page::Upcoming | Page::Completed) {
                                s.child(self.daily_page(p, cx))
                            } else if matches!(self.page, Page::Settings | Page::Trash) {
                                s.child(self.tools_page(p, cx))
                            } else if let Page::Project(id) = self.page {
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
                    )),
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
                    .child(self.action("Shortcuts", p, cx, |b, _, cx| {
                        b.selection.help = !b.selection.help;
                        cx.notify()
                    }))
                    .child(self.error.clone().unwrap_or_else(|| {
                        if self.busy {
                            "Saving…".into()
                        } else {
                            String::new()
                        }
                    })),
            )
            .when(
                self.page == Page::Horizons
                    && self.panel.is_none()
                    && self.full.is_none()
                    && !self.busy,
                |s| {
                    s.when_some(self.move_notice.as_ref(), |s, (id, _)| {
                        let id = *id;
                        let item = self.item(id);
                        let label = planning::when_label(item.lane, item.period, day);
                        s.child(
                            div()
                                .absolute()
                                .bottom(px(54.))
                                .left_0()
                                .right_0()
                                .flex()
                                .justify_center()
                                .child(
                                    div()
                                        .occlude()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .rounded_lg()
                                        .shadow_lg()
                                        .bg(p.paper)
                                        .border_1()
                                        .border_color(p.line)
                                        .p_2()
                                        .text_sm()
                                        .child(format!("Moved to {label}"))
                                        .child(
                                            self.action("View", p, cx, move |b, _, cx| {
                                                b.view_moved(id, cx)
                                            })
                                            .text_color(p.accent),
                                        )
                                        .child(
                                            self.action("Undo", p, cx, |b, _, cx| b.undo_last(cx))
                                                .text_color(p.accent),
                                        ),
                                ),
                        )
                    })
                },
            )
            .when_some(self.full.as_ref(), |s, (id, d)| {
                s.child(self.document(self.item(*id), d, p, window, cx))
            })
            .when(
                self.details_changed(cx) || (self.full.is_some() && self.panel.is_some()),
                |s| s.child(div().absolute().inset_0().occlude()),
            )
            .when_some(self.inspector.as_ref(), |s, inspector| {
                s.child(self.popover(inspector, p, window, cx))
                    .child(deferred(div().absolute().inset_0().occlude()).with_priority(2))
            })
            .when_some(self.panel.as_ref(), |s, panel| {
                if let Panel::NewBoard(name, draft) = panel {
                    s.child(self.chooser(name, draft, p, window, cx))
                } else {
                    s.child(self.popover(panel, p, window, cx))
                }
            })
    }
}
