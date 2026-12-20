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
#[path = "shortcuts.rs"]
mod shortcuts;
#[path = "spans.rs"]
mod spans;
use email_drop::{Destination, EmailDrop};
#[path = "kanban.rs"]
mod kanban;
#[cfg(any(target_os = "windows", target_os = "macos"))]
mod menu;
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
#[cfg(windows_menu)]
mod windows;
#[cfg(all(test, windows_menu))]
mod windows_tests;

fn title_height() -> Pixels {
    if cfg!(windows_menu) {
        gpui_kit::component::TITLE_BAR_HEIGHT
    } else {
        px(0.)
    }
}

fn workspace_size(w: &Window) -> Size<Pixels> {
    let mut size = w.viewport_size();
    size.height -= title_height();
    size
}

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

const SIDEBAR_WIDTH: f32 = 180.;
const LANE_WIDTH: f32 = 200.;
// Opening the sidebar must not turn a five-lane board back into four lanes.
const SIDEBAR_MIN: f32 = SIDEBAR_WIDTH + LANE_WIDTH * Horizon::BOARD.len() as f32;

fn sidebar_visible(w: &Window, sidebar: bool) -> bool {
    sidebar && w.viewport_size().width >= px(SIDEBAR_MIN)
}

fn content_width(w: &Window, sidebar: bool) -> f32 {
    f32::from(w.viewport_size().width)
        - if sidebar_visible(w, sidebar) {
            SIDEBAR_WIDTH
        } else {
            0.
        }
}

fn icon(name: &'static str, color: Rgba) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .text_color(color)
        .size(px(16.))
        .flex_shrink_0()
}

fn visible_lanes(width: f32) -> usize {
    ((width / LANE_WIDTH).floor() as usize).clamp(1, Horizon::BOARD.len())
}

impl Page {
    const PRIMARY: [Self; 4] = [Self::Inbox, Self::Today, Self::Horizons, Self::Calendar];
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

enum Panel {
    UndoHistory(usize),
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

mod calendars;
mod drafts;
mod effects;
#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[path = "external_tests.rs"]
mod external_tests;
mod flush;
mod history;
mod ipc;
mod notes;
mod popover;
mod rows;
mod ui;
mod view;

pub struct Board {
    window: AnyWindowHandle,
    continuation: Option<flush::Continuation>,
    external: crate::external::Calendar,
    #[cfg(all(target_os = "macos", feature = "eventkit"))]
    calendar_reader: calendars::Native,
    period_notes: std::collections::HashMap<Placement, String>,
    note_editor: Option<(Placement, Entity<InputState>)>,
    saved_searches: Vec<String>,
    selection: selection::Selection,
    guide: bool,
    tools: settings::Tools,
    ipc_listener: Option<horizons_ipc::Listener>,
    recovery: Option<settings::Recovery>,
    refresh_epoch: u64,
    db: Arc<Database>,
    items: Vec<Item>,
    projects: Vec<Project>,
    lists: std::collections::HashSet<i64>,
    adding_card: Option<(i64, i64)>,
    inline: Option<(Page, Placement)>,
    drafts: drafts::CaptureDrafts,
    timeline: ScrollHandle,
    pending_timeline: Option<(NaiveDate, Pixels)>,
    any_time: hours::AnyTime,
    demo: bool,
    sky: Arc<RenderImage>,
    panel: Option<Panel>,
    // Preserve the compact editor (including its inputs and scroll position)
    // while a task property is being edited.
    inspector: Option<Panel>,
    picker: Option<NaiveDate>,
    typing_deadline: bool,
    move_notice: Option<(i64, Task<()>)>,
    details_width: f32,
    full: Option<(i64, details::Editor)>,
    position: Point<Pixels>,
    page: Page,
    capture: Entity<InputState>,
    show_completed: bool,
    #[cfg(target_os = "macos")]
    menu_state: Option<menu::MenuState>,
    #[cfg(windows_menu)]
    windows_menu: Option<windows::OpenMenu>,
    sidebar: bool,
    calendar_expanded: bool,
    selected: NaiveDate,
    agenda: ScrollHandle,
    span_scroll: ScrollHandle,
    span_grab: std::rc::Rc<std::cell::Cell<NaiveDate>>,
    month_scroll: ScrollHandle,
    horizon_scroll: ScrollHandle,
    lane_anchor: Horizon,
    task_drag: Option<WeakEntity<calendar::Dragged>>,
    periods: [NaiveDate; 5],
    last_day: NaiveDate,
    focus: FocusHandle,
    commands: Commands,
    history_scroll: ScrollHandle,
    #[cfg(target_os = "macos")]
    pub(crate) promised_email: Option<crate::promises::Delivery>,
    busy: bool,
    pub(crate) error: Option<String>,
}

impl Board {
    // Outside-click handlers run before a menu button can prevent focus changes.
    fn menu_click(&self, event: &MouseDownEvent) -> bool {
        #[cfg(windows_menu)]
        if self.windows_menu.is_some() {
            return true;
        }
        event.position.y >= px(0.) && event.position.y < title_height()
    }

    pub fn new(
        db: Arc<Database>,
        items: Vec<Item>,
        projects: Vec<Project>,
        demo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Horizons owns one board per application, including in the test harness.
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        menu::install(cx);
        #[cfg(windows_menu)]
        windows::install(window, cx);
        gpui_kit::component::theme::Theme::update(cx, |theme| {
            theme.colors.caret = Palette::new(theme.mode.is_dark()).accent.into();
        });
        let capture = cx.new(|cx| InputState::new(window, cx).placeholder("Add a task or idea…"));
        cx.subscribe_in(&capture, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.capture_item(cx)
            } else if matches!(event, InputEvent::Change) {
                cx.notify();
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
        #[cfg(all(target_os = "macos", feature = "eventkit"))]
        if !demo {
            cx.observe_window_activation(window, |b, w, cx| {
                if w.is_window_active()
                    && b.external.visible
                    && matches!(b.page, Page::Hours | Page::Settings)
                {
                    b.calendar_reader.refresh = true;
                    cx.notify();
                }
            })
            .detach();
        }
        let startup = store::recovery::preference(&db, "startup");
        let mut board = Self {
            window: window.window_handle(),
            continuation: None,
            external: crate::external::Calendar::with_selection(crate::calendar_preferences::load(
                demo,
            )),
            #[cfg(all(target_os = "macos", feature = "eventkit"))]
            calendar_reader: Default::default(),
            calendar_expanded: true,
            period_notes: Default::default(),
            note_editor: None,
            saved_searches: vec![],
            selection: Default::default(),
            guide: false,
            tools: Default::default(),
            db,
            projects,
            lists: Default::default(),
            adding_card: None,
            inline: None,
            drafts: Default::default(),
            timeline: ScrollHandle::new(),
            pending_timeline: None,
            any_time: Default::default(),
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
            show_completed: false,
            #[cfg(target_os = "macos")]
            menu_state: None,
            #[cfg(windows_menu)]
            windows_menu: None,
            sidebar: true,
            selected: now,
            agenda: ScrollHandle::new(),
            span_scroll: ScrollHandle::new(),
            span_grab: std::rc::Rc::new(std::cell::Cell::new(now)),
            month_scroll: ScrollHandle::new(),
            horizon_scroll: ScrollHandle::new(),
            lane_anchor: Horizon::Today,
            task_drag: None,
            periods: [now; 5],
            last_day: now,
            focus,
            commands: Commands::default(),
            history_scroll: ScrollHandle::new(),
            items,
            demo,
            sky: landscape(),
            panel: None,
            inspector: None,
            picker: None,
            typing_deadline: false,
            move_notice: None,
            details_width: 440.,
            full: None,
            position: point(px(0.), px(0.)),
            #[cfg(target_os = "macos")]
            promised_email: None,
            ipc_listener: None,
            recovery: None,
            refresh_epoch: 0,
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
            board.refresh_tools(cx);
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
        let Some(panel) = self.flush_with(cx, panel, move |b, _, cx, p| b.open(p, at, cx)) else {
            return;
        };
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
        self.typing_deadline = false;
        self.selection.help = false;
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
}

impl Board {
    fn reveal_lane(&mut self, lane: Horizon) {
        self.lane_anchor = lane;
        self.scroll_to_anchor(f32::from(self.horizon_scroll.bounds().size.width));
    }

    fn scroll_to_anchor(&self, width: f32) {
        let count = visible_lanes(width);
        let first = (self.lane_anchor as usize).min(Horizon::BOARD.len() - count);
        self.horizon_scroll
            .set_offset(point(px(-width * first as f32 / count as f32), px(0.)));
    }

    fn align_lanes(&mut self, width: f32) {
        let previous = f32::from(self.horizon_scroll.bounds().size.width);
        if (previous - width).abs() < 0.5 {
            return;
        }
        // A manual scroll can supersede a shortcut. Keep the new leading lane
        // across resizes, including a trip through the full five-column layout.
        if previous > 0. {
            let count = visible_lanes(previous);
            let first = (-f32::from(self.horizon_scroll.offset().x) * count as f32 / previous)
                .round() as usize;
            let last_start = Horizon::BOARD.len() - count;
            if first != (self.lane_anchor as usize).min(last_start) {
                self.lane_anchor = Horizon::BOARD[first.min(last_start)];
            }
        }
        if let Some((Page::Horizons, place)) = self.inline {
            self.lane_anchor = place.lane;
        }
        self.scroll_to_anchor(width);
    }
}
#[cfg(test)]
#[::core::prelude::v1::test]
fn compact_board_shows_whole_columns() {
    for (width, expected) in [
        (480., 2),
        (560., 2),
        (600., 3),
        (940., 4),
        (1000., 5),
        (1600., 5),
    ] {
        assert_eq!(visible_lanes(width), expected);
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn compact_shortcuts_scroll_without_changing_periods() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(store::open(root.path(), true, today_date()).unwrap());
    let items = store::load(&db).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, vec![], true, w, cx));
    cx.simulate_resize(size(px(560.), px(680.)));
    cx.run_until_parked();
    let periods = cx.update(|w, cx| {
        w.draw(cx).clear(cx);
        board.read(cx).periods
    });
    for (button, first) in [
        ("jump-Lifetime", 3),
        ("jump-Week", 1),
        ("jump-Year", 3),
        ("jump-Month", 2),
        ("jump-Day", 0),
    ] {
        let at = cx.debug_bounds(button).expect("compact shortcut").center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.draw(cx).clear(cx);
            let b = board.read(cx);
            assert_eq!(
                b.horizon_scroll.offset().x,
                px(-280. * first as f32),
                "{button}"
            );
            assert_eq!(b.periods, periods);
            assert!(b.panel.is_none() && b.page == Page::Horizons);
        });
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn resize_keeps_the_selected_lane_across_sidebar_transitions() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(store::open(root.path(), false, today_date()).unwrap());
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    cx.simulate_resize(size(px(560.), px(680.)));
    cx.update(|w, cx| w.draw(cx).clear(cx));
    let at = cx.debug_bounds("jump-Lifetime").unwrap().center();
    cx.simulate_click(at, Modifiers::default());
    cx.update(|w, cx| w.draw(cx).clear(cx));
    for (width, lanes, sidebar) in [
        (720., 3, false),
        (900., 4, false),
        (1000., 5, false),
        (1120., 5, false),
        (1180., 5, true),
        (1440., 5, true),
        (480., 2, false),
    ] {
        cx.simulate_resize(size(px(width), px(680.)));
        cx.update(|w, cx| {
            w.draw(cx).clear(cx);
            let b = board.read(cx);
            let actual = content_width(w, b.sidebar);
            assert_eq!(sidebar_visible(w, b.sidebar), sidebar);
            assert_eq!(visible_lanes(actual), lanes);
            assert_eq!(b.horizon_scroll.bounds().size.width, px(actual));
            let expected = -actual * (Horizon::BOARD.len() - lanes) as f32 / lanes as f32;
            assert!(
                (b.horizon_scroll.offset().x - px(expected)).abs() <= px(1.),
                "width {width}"
            );
        });
    }
}
