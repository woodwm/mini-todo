use crate::application::{Commands, PreparedCommand};
use crate::domain::{Change, Horizon, Item, Placement, Project, Repeat, Schedule};
use bearing_core::{
    Workspace,
    service::{Assignment, ColumnId, ProjectId},
};
use chrono::{Datelike, Duration, Local, Months, NaiveDate};
#[path = "actions.rs"]
mod actions;
#[path = "agenda.rs"]
mod agenda;
#[path = "backlog.rs"]
mod backlog;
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
#[path = "edge_scroll.rs"]
mod edge_scroll;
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
    Agenda,
    Completed,
    Inbox,
    Horizons,
    CalendarGrid,
    Week,
    Month,
    Year,
    Day,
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
    const PRIMARY: [Self; 3] = [Self::Inbox, Self::Horizons, Self::CalendarGrid];
    const CALENDAR: [Self; 5] = [Self::Day, Self::Week, Self::Month, Self::Year, Self::Agenda];
    const UTILITIES: [Self; 2] = [Self::Completed, Self::Settings];

    fn parent(self) -> Self {
        match self {
            Self::Trash => Self::Settings,
            page if Self::CALENDAR.contains(&page) => Self::CalendarGrid,
            page => page,
        }
    }
    fn is_planner(self) -> bool {
        matches!(self, Self::Week | Self::Month | Self::Year)
    }
    fn title(self) -> &'static str {
        match self {
            Self::Inbox => "Backlog",
            Self::Agenda => "Agenda",
            Self::Completed => "Completed",
            Self::Trash => "Trash",
            Self::Settings => "Settings",
            Self::Horizons => "Horizons",
            Self::CalendarGrid => "Calendar",
            Self::Week => "Week",
            Self::Month => "Month",
            Self::Year => "Year",
            Self::Day => "Day",
            Self::Project(_) => "Project board",
        }
    }
}

#[cfg(all(target_os = "macos", feature = "preview"))]
pub(crate) fn is_capture() -> bool {
    launch::CLOCK.get().is_some()
}

fn local_time() -> chrono::NaiveDateTime {
    #[cfg(all(target_os = "macos", feature = "preview"))]
    if let Some(now) = launch::CLOCK.get() {
        return *now;
    }
    Local::now().naive_local()
}

pub(crate) fn today_date() -> NaiveDate {
    local_time().date()
}

use gpui_kit::{
    component::input::{Input, InputEvent, InputState},
    prelude::FluentBuilder,
    *,
};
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
        #[cfg(all(target_os = "macos", feature = "preview"))]
        let dark = dark && launch::CLOCK.get().is_none();
        let color = |light, night| rgb(if dark { night } else { light });
        Self {
            paper: color(0xfffefa, 0x1e2024),
            field_hover: color(0xfaf9f6, 0x242529),
            field_active: color(0xf8f7f4, 0x2b2b2d),
            field_border: color(0xd8d3ca, 0x787a83),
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
    DatePicker,
    GoToDate,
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
    Choose(backlog::Choose),
    List(Placement),
    Inspect(i64, Option<Box<details::Editor>>),
    InspectMenu(i64, FocusHandle),
    Task(TaskEditor),
}

mod calendars;
mod date_picker;
mod drafts;
mod editors;
mod effects;
#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[path = "external_tests.rs"]
mod external_tests;
mod flush;
mod history;
mod ipc;
pub(crate) mod launch;
mod notes;
mod operations;
#[cfg(test)]
mod parity;
#[cfg(all(target_os = "macos", feature = "preview"))]
pub(crate) mod performance;
mod popover;
mod reminder_cards;
mod reminder_ui;
mod reminders;
mod rows;
mod ui;
mod view;

pub struct Board {
    window: AnyWindowHandle,
    operations: operations::Operations,
    editors: editors::Editors,
    external: crate::external::Calendar,
    calendar_reader: calendars::Reader,
    period_notes: std::collections::HashMap<Placement, String>,
    saved_searches: Vec<String>,
    selection: selection::Selection,
    guide: bool,
    tools: settings::Tools,
    reminders: reminders::State,
    pub(crate) updates: crate::updates::Updates,
    ipc_listener: Option<bearing_ipc::Listener>,
    db: Workspace,
    items: Vec<Item>,
    projects: Vec<Project>,
    lists: std::collections::HashSet<i64>,
    horizon_lists: std::collections::HashSet<i64>,
    drafts: drafts::CaptureDrafts,
    timeline: ScrollHandle,
    timeline_detail: bool,
    // The first minute of the grid that the scroll offset refers to.
    timeline_start: u16,
    pending_timeline: Option<(NaiveDate, Pixels)>,
    any_time: hours::AnyTime,
    day_attention_expanded: bool,
    #[cfg(windows_menu)]
    profile: launch::Profile,
    #[cfg(test)]
    test_dark: Option<bool>,
    demo: bool,
    sky: Arc<RenderImage>,
    move_notice: Option<(i64, Task<()>)>,
    details_width: f32,
    position: Point<Pixels>,
    page: Page,
    capture: Entity<InputState>,
    show_completed: bool,
    backlog_expanded: bool,
    // Room for a third row action without squeezing titles.
    backlog_wide: bool,
    #[cfg(target_os = "macos")]
    menu_state: Option<menu::MenuState>,
    #[cfg(windows_menu)]
    windows_menu: Option<windows::OpenMenu>,
    sidebar: bool,
    calendar_expanded: bool,
    selected: NaiveDate,
    agenda: ScrollHandle,
    goal_scroll: ScrollHandle,
    span_scroll: ScrollHandle,
    span_grab: std::rc::Rc<std::cell::Cell<NaiveDate>>,
    month_scroll: ScrollHandle,
    horizon_scroll: ScrollHandle,
    lane_anchor: Horizon,
    task_drag: Option<WeakEntity<calendar::Dragged>>,
    reorder_drag: Option<WeakEntity<planning::ReorderPreview>>,
    periods: [NaiveDate; 5],
    last_day: NaiveDate,
    focus: FocusHandle,
    deadline_apply: FocusHandle,
    commands: Commands,
    history_scroll: ScrollHandle,
    #[cfg(target_os = "macos")]
    pub(crate) promised_email: Option<crate::promises::Delivery>,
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

    #[cfg(all(test, any(windows_menu, all(target_os = "macos", feature = "preview"))))]
    pub(crate) fn new(
        db: Workspace,
        items: Vec<Item>,
        projects: Vec<Project>,
        demo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let launch = launch::Launch::parse(demo.then(|| "--demo".to_owned()));
        Self::from_launch(db, items, projects, launch, window, cx)
    }

    pub(crate) fn from_launch(
        db: Workspace,
        items: Vec<Item>,
        projects: Vec<Project>,
        launch: launch::Launch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let demo = launch.profile != launch::Profile::Personal;
        // Horizons owns one board per application, including in the test harness.
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        menu::install(cx);
        #[cfg(windows_menu)]
        windows::install(window, cx);
        #[cfg(all(target_os = "macos", feature = "preview"))]
        if launch::CLOCK.get().is_some() {
            use gpui_kit::component::theme::{Theme, ThemeMode};
            Theme::change(ThemeMode::Light, Some(window), cx);
        }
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
                        if board.page == Page::Day || board.last_day != today_date() {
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
        if !demo {
            cx.observe_window_activation(window, |b, w, cx| {
                if w.is_window_active() && b.external.visible && calendars::supported_page(b.page) {
                    b.calendar_reader.refresh = true;
                    cx.notify();
                }
            })
            .detach();
        }
        let startup = db.preference("startup");
        let page = launch.initial_page(&projects, startup.as_deref());
        let mut board = Self {
            window: window.window_handle(),
            operations: Default::default(),
            editors: Default::default(),
            external: crate::external::Calendar::with_selection(crate::calendar_preferences::load(
                demo,
            )),
            calendar_reader: Default::default(),
            calendar_expanded: true,
            period_notes: Default::default(),
            saved_searches: vec![],
            selection: Default::default(),
            guide: false,
            tools: Default::default(),
            reminders: Default::default(),
            updates: Default::default(),
            db,
            projects,
            lists: Default::default(),
            horizon_lists: Default::default(),
            drafts: Default::default(),
            timeline: ScrollHandle::new(),
            timeline_detail: false,
            timeline_start: 0,
            pending_timeline: None,
            any_time: Default::default(),
            day_attention_expanded: false,
            page,
            capture,
            show_completed: false,
            backlog_expanded: false,
            backlog_wide: true,
            #[cfg(target_os = "macos")]
            menu_state: None,
            #[cfg(windows_menu)]
            windows_menu: None,
            sidebar: true,
            selected: now,
            agenda: ScrollHandle::new(),
            goal_scroll: ScrollHandle::new(),
            span_scroll: ScrollHandle::new(),
            span_grab: std::rc::Rc::new(std::cell::Cell::new(now)),
            month_scroll: ScrollHandle::new(),
            horizon_scroll: ScrollHandle::new(),
            lane_anchor: Horizon::Today,
            task_drag: None,
            reorder_drag: None,
            periods: [now; 5],
            last_day: now,
            focus,
            deadline_apply: cx.focus_handle(),
            commands: Commands::default(),
            history_scroll: ScrollHandle::new(),
            items,
            #[cfg(test)]
            test_dark: None,
            demo,
            #[cfg(windows_menu)]
            profile: launch.profile,
            sky: landscape(),
            move_notice: None,
            details_width: 440.,
            position: point(px(0.), px(0.)),
            #[cfg(target_os = "macos")]
            promised_email: None,
            ipc_listener: None,
            error: None,
        };
        #[cfg(all(target_os = "macos", feature = "preview"))]
        if launch.board_list
            && let Page::Project(id) = board.page
        {
            board.lists.insert(id);
        }
        if launch.find {
            board.search(None, point(px(80.), px(80.)), window, cx);
        }
        board.load_profile_preferences();
        if matches!(board.page, Page::Settings | Page::Trash) {
            board.refresh_tools(cx);
        }
        if board.page == Page::Day {
            board.reveal_hours()
        } else if board.page == Page::Year {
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
    fn start_task(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let lane = match self.page {
            Page::Inbox | Page::Project(_) | Page::Settings | Page::Trash => Horizon::Inbox,
            Page::Month => Horizon::Week,
            Page::Year => Horizon::Month,
            _ => Horizon::Today,
        };
        let date = if self.page == Page::Agenda {
            today_date() + Duration::days(1)
        } else if lane.undated() || self.page == Page::Completed {
            today_date()
        } else if matches!(self.page, Page::CalendarGrid | Page::Day) || self.page.is_planner() {
            self.selected
        } else {
            self.periods[lane as usize]
        };
        self.open_task(None, Placement::new(lane, date), None, None, w, cx)
    }
    fn open(&mut self, panel: Panel, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(panel) = self.flush_with(cx, panel, move |b, _, cx, p| b.open(p, at, cx)) else {
            return;
        };
        self.editors.open(panel);
        self.position = at;
        self.error = None;
        self.selection.help = false;
        self.drafts.inline = None;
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
            item.project.map(|id| Assignment {
                project: ProjectId(id),
                column: item.column.map(ColumnId),
            })
        } else if let Page::Project(id) = self.page {
            let column = if self.editors.panel.is_none() {
                self.active_column(id)
            } else {
                None
            };
            Some(Assignment {
                project: ProjectId(id),
                column,
            })
        } else {
            None
        };
        self.write(
            Change::Create {
                title,
                place,
                parent,
                schedule,
                project: project.map(Assignment::target),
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
        if let Some((Page::Horizons, place)) = self.drafts.inline {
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
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let items = db.load().unwrap();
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
            assert!(b.editors.panel.is_none() && b.page == Page::Horizons);
        });
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn resize_keeps_the_selected_lane_across_sidebar_transitions() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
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
