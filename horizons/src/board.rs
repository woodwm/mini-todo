use crate::application::{Commands, PreparedCommand};
use crate::domain::{Change, Horizon, Item, Placement, Project, Repeat, Schedule};
use bearing_core::{
    Workspace,
    service::{Assignment, ColumnId, ProjectId},
};
use chrono::{Datelike, Duration, Local, Months, NaiveDate};
mod actions;
mod agenda;
mod announce;
mod backlog;
mod calendar;
pub(crate) mod capture;
mod date_help;
mod days;
mod details;
mod email_drop;
mod hours;
mod inbox;
mod planning;
mod problem_report;
mod selection;
mod settings;
mod shortcuts;
mod spans;
mod theme;
use email_drop::{Destination, EmailDrop};
mod edge_scroll;
mod kanban;
mod lanes;
use lanes::{SIDEBAR_MIN, SIDEBAR_WIDTH, content_width, sidebar_visible, visible_lanes};
#[cfg(any(target_os = "windows", target_os = "macos"))]
mod menu;
mod months;
mod navigation;
mod page;
use page::Page;
mod palette;
use palette::{Palette, landscape};
mod templates;
mod type_scale;
pub(crate) use templates::seed_board_demo;
use type_scale::{DISPLAY, HEADING, TypeScale};
#[cfg(all(test, target_os = "macos", feature = "preview"))]
mod undo;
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

fn icon(name: &'static str, color: Rgba) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .text_color(color)
        .size(px(16.))
        .flex_shrink_0()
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
mod external_tests;
mod flush;
mod focus;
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
mod sync;
mod ui;
mod view;

pub struct Board {
    window: AnyWindowHandle,
    operations: operations::Operations,
    sync: sync::State,
    editors: editors::Editors,
    external: crate::external::Calendar,
    calendar_reader: calendars::Reader,
    period_notes: std::collections::HashMap<Placement, String>,
    saved_searches: Vec<String>,
    selection: selection::Selection,
    guide: bool,
    tools: settings::Tools,
    reminders: reminders::State,
    problem_report: problem_report::State,
    pub(crate) updates: crate::updates::Updates,
    ipc_listener: Option<bearing_ipc::Listener>,
    db: Workspace,
    items: Vec<Item>,
    projects: Vec<Project>,
    lists: std::collections::HashSet<i64>,
    horizon_lists: std::collections::HashSet<i64>,
    /// Whether a board's List has room to line its details up in columns.
    list_aligned: std::cell::Cell<bool>,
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
    demo: bool,
    sky: Arc<RenderImage>,
    move_notice: Option<(i64, Task<()>)>,
    announcer: announce::Announcer,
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
    #[cfg(any(target_os = "macos", target_os = "windows"))]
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
        theme::Choice::parse(db.preference(theme::Choice::PREFERENCE).as_deref()).apply(cx);
        theme::sync_components(window, cx);
        Self::observe_theme(window, cx);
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
        let problem_report = problem_report::State::new(&db);
        let mut board = Self {
            window: window.window_handle(),
            operations: Default::default(),
            sync: Default::default(),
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
            problem_report,
            updates: Default::default(),
            db,
            projects,
            lists: Default::default(),
            horizon_lists: Default::default(),
            list_aligned: Default::default(),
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
            demo,
            #[cfg(windows_menu)]
            profile: launch.profile,
            sky: landscape(),
            move_notice: None,
            announcer: Default::default(),
            details_width: 440.,
            position: point(px(0.), px(0.)),
            #[cfg(any(target_os = "macos", target_os = "windows"))]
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
