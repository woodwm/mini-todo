use super::popover::anchor::{AnchorSource, Hang};
use super::*;

mod keys;
pub(super) mod sidebar;
use sidebar::{Item, SidebarView, Stops};

impl Page {
    pub(super) fn can_go_to_today(self) -> bool {
        matches!(self, Self::Horizons | Self::CalendarGrid | Self::Day) || self.is_planner()
    }
}

impl Board {
    pub(super) fn navigate_to(&mut self, page: Page, w: &mut Window, cx: &mut Context<Self>) {
        if !self.flush_before(cx, move |b, w, cx| b.navigate_to(page, w, cx)) {
            return;
        }
        self.selection.help = false;
        if page.is_planner() {
            self.open_planner(page, self.selected, w, cx);
            return;
        }
        if page == Page::Inbox {
            self.open_inbox(w, cx);
            return;
        }
        if matches!(page, Page::Trash | Page::Settings) {
            self.refresh_tools(cx);
        }
        self.page = page;
        if page == Page::Day {
            self.reveal_hours()
        }
        self.editors.close_panel();
        self.focus.focus(w, cx);
        cx.notify()
    }

    pub(super) fn go_to_today(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || !self.page.can_go_to_today() {
            return;
        }
        if self.page == Page::Horizons {
            self.reveal_lane(Horizon::Today);
        }
        self.go_to_date(today_date(), w, cx);
    }

    /// Moves the calendar views and every Horizons column to `date`. Pages
    /// without dates open Day.
    pub(super) fn go_to_date(&mut self, date: NaiveDate, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        if !self.flush_before(cx, move |b, w, cx| b.go_to_date(date, w, cx)) {
            return;
        }
        self.selection.help = false;
        self.drafts.inline = None;
        self.periods.fill(date);
        self.selected = date;
        match self.page {
            Page::Horizons => {
                self.editors.close_panel();
                self.focus.focus(w, cx);
                cx.notify();
            }
            Page::Day | Page::CalendarGrid => self.open_planner(self.page, date, w, cx),
            page if page.is_planner() => self.open_planner(page, date, w, cx),
            _ => self.open_planner(Page::Day, date, w, cx),
        }
    }

    pub(super) fn open_planner(
        &mut self,
        page: Page,
        date: NaiveDate,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.flush_before(cx, move |b, w, cx| b.open_planner(page, date, w, cx)) {
            return;
        }
        self.page = page;
        self.editors.close_panel();
        self.selected = date;
        if page == Page::Day {
            self.reveal_hours()
        } else if page == Page::Year {
            self.reveal_month(w)
        } else if matches!(page, Page::Week | Page::Month) {
            self.reveal_period()
        }
        self.focus.focus(w, cx);
        cx.notify()
    }

    pub(super) fn start_inbox_task(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.add_at(
            Placement::new(Horizon::Inbox, today_date()),
            point(px(80.), px(80.)),
            w,
            cx,
        );
    }

    pub(super) fn start_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.search(None, point(px(80.), px(70.)), w, cx);
    }

    pub(super) fn page_label(&self) -> String {
        if let Page::Project(id) = self.page {
            self.project_name(id).to_string()
        } else {
            self.page.title().to_owned()
        }
    }

    pub(super) fn navigation(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let wide = view_size(w).width >= px(SIDEBAR_MIN);
        div()
            .flex()
            .min_w_0()
            .items_center()
            .gap_1()
            .when(view_size(w).width < px(580.), |s| s.text_detail().gap_0())
            .when(wide, |s| {
                s.child(
                    div()
                        .id("toggle")
                        .debug_selector(|| "header-toggle".into())
                        .role(Role::Button)
                        .map(|el| ui::keyboard_control(el, p))
                        .aria_label("Toggle sidebar")
                        .aria_expanded(self.sidebar)
                        .tooltip(planning::hint(if self.sidebar {
                            "Hide sidebar"
                        } else {
                            "Show sidebar"
                        }))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .p_1()
                        .rounded_md()
                        .hover(move |s| s.bg(p.wash))
                        .text_color(p.muted)
                        .child(icon(
                            if self.sidebar {
                                "panel-left-close"
                            } else {
                                "panel-left-open"
                            },
                            p.muted,
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.sidebar = !this.sidebar;
                            cx.notify()
                        })),
                )
            })
            .when(!wide || !self.sidebar, |s| {
                s.child(
                    div()
                        .id("pages")
                        .debug_selector(|| "header-pages".into())
                        .min_w_0()
                        .max_w(px(160.))
                        .truncate()
                        .role(Role::Button)
                        .map(|el| ui::keyboard_control(el, p))
                        .aria_label(format!("Switch views, {}", self.page_label()))
                        .tooltip(planning::hint("Switch views"))
                        .cursor_pointer()
                        .p_1()
                        .rounded_md()
                        .bg(p.wash)
                        .child(format!("{} ▾", self.page_label()))
                        .anchor_source(&self.editors.anchors, "pages", Hang::Control)
                        .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                            this.open(Panel::Pages, e.position(), cx)
                        })),
                )
            })
    }
    fn page_button(
        &self,
        page: Page,
        sidebar: bool,
        stops: Option<&Stops>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id(page.title())
            .role(Role::Button)
            .map(|el| ui::keyboard_control(el, p))
            .map(|el| Stops::attach(stops, Item::Page(page), el))
            .aria_label(page.title())
            .aria_selected(self.page == page)
            .when(page == Page::Inbox, |s| {
                s.email_drop(Destination::Inbox, p, cx)
            })
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py(px(if sidebar { 7. } else { 5. }))
            .rounded_md()
            .cursor_pointer()
            .hover(move |s| s.bg(p.line))
            .when(sidebar, |s| {
                s.mb_1().child(icon(
                    match page {
                        Page::Inbox => "inbox",
                        Page::Horizons => "layout-dashboard",
                        Page::CalendarGrid => "calendar",
                        Page::Completed => "circle-check",
                        Page::Settings => "settings",
                        _ => "folder",
                    },
                    if page == self.page { p.accent } else { p.muted },
                ))
            })
            .when(
                page == self.page
                    || (sidebar
                        && page == self.page.parent()
                        && (page != Page::CalendarGrid || !self.calendar_expanded)),
                |s| {
                    s.bg(if sidebar { p.paper } else { p.today })
                        .text_color(p.accent)
                        .font_weight(FontWeight::SEMIBOLD)
                },
            )
            .child(page.title())
            .when(
                page == Page::Settings
                    && self.updates.prefs.release.is_some()
                    && !self.updates.snoozed(),
                |s| {
                    s.aria_label("Settings, update available")
                        .child(div().size(px(7.)).rounded_full().bg(p.accent))
                },
            )
            .when(page == Page::Inbox && self.backlog_count() > 0, |s| {
                s.child(div().flex_1()).child(
                    div()
                        .text_detail()
                        .text_color(p.muted)
                        .child(self.backlog_count().to_string()),
                )
            })
            .on_click(cx.listener(move |this, _, w, cx| this.navigate_to(page, w, cx)))
    }
    pub(super) fn new_button(
        &self,
        compact: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        ui::primary_button("new", p)
            .debug_selector(|| "header-new-task".into())
            .track_focus(&self.editors.focus.new_task(cx))
            .aria_label("New task")
            .tooltip(planning::hint(shortcuts::NEW_HINT))
            .when(compact, |s| s.px_2())
            .gap_1()
            .child(icon("plus", p.paper))
            .when(!compact, |s| s.child("New task"))
            .on_click(cx.listener(|this, _, w, cx| this.start_task(w, cx)))
    }

    pub(super) fn search_button(
        &self,
        compact: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id("find")
            .debug_selector(|| "header-search".into())
            .role(Role::Button)
            .map(|el| ui::keyboard_control(el, p))
            .aria_label("Search")
            .tooltip(planning::hint(shortcuts::SEARCH_HINT))
            .rounded_md()
            .hover(move |s| s.bg(p.line))
            .cursor_pointer()
            .text_color(p.muted)
            .px_2()
            .py_1()
            .flex()
            .items_center()
            .gap_2()
            .child(icon("search", p.muted))
            .when(!compact, |s| s.child("Search"))
            .on_click(
                cx.listener(|this, e: &ClickEvent, w, cx| this.search(None, e.position(), w, cx)),
            )
    }

    fn toggle_calendar(&mut self, cx: &mut Context<Self>) {
        let value = if self.calendar_expanded { "off" } else { "on" };
        let saved = self.db.set("calendar_expanded", value);
        match self.noted(crate::report::Operation::Preference, saved) {
            Ok(()) => self.calendar_expanded = !self.calendar_expanded,
            Err(e) => self.error = Some(e.to_string()),
        }
        cx.notify()
    }

    pub(super) fn primary_links(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        self.primary_links_with(None, p, cx)
    }

    fn primary_links_with(&self, stops: Option<&Stops>, p: Palette, cx: &mut Context<Self>) -> Div {
        div()
            .children(Page::PRIMARY.into_iter().map(|page| {
                let button = self.page_button(page, true, stops, p, cx);
                div()
                    .flex()
                    .items_center()
                    .child(div().flex_1().child(button))
                    .when(page == Page::CalendarGrid, |s| {
                        s.child(
                            div()
                                .id("calendar-disclosure")
                                .role(Role::Button)
                                .map(|el| ui::keyboard_control(el, p))
                                .map(|el| Stops::attach(stops, Item::CalendarViews, el))
                                .aria_label("Calendar views")
                                .aria_expanded(self.calendar_expanded)
                                .cursor_pointer()
                                .rounded_md()
                                .p_2()
                                .tooltip(planning::hint(if self.calendar_expanded {
                                    "Collapse calendar views"
                                } else {
                                    "Expand calendar views"
                                }))
                                .hover(move |s| s.bg(p.line))
                                .child(
                                    icon(
                                        if self.calendar_expanded {
                                            "chevron-down"
                                        } else {
                                            "chevron-right"
                                        },
                                        p.ink,
                                    )
                                    .size(px(16.)),
                                )
                                .on_click(cx.listener(|b, _, _, cx| b.toggle_calendar(cx))),
                        )
                    })
            }))
            .when(self.calendar_expanded, |s| {
                s.child(
                    div()
                        .ml_4()
                        .border_l_1()
                        .border_color(p.line)
                        .pl_2()
                        .text_body()
                        .children(
                            Page::CALENDAR
                                .into_iter()
                                .map(|page| self.page_button(page, false, stops, p, cx)),
                        ),
                )
            })
    }

    // macOS offers Quick Capture in the menu bar, which is always in view.
    #[cfg(any(windows_menu, not(target_os = "macos")))]
    fn capture_link(
        &self,
        stops: Option<&Stops>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id("sidebar-quick-capture")
            .debug_selector(|| "sidebar-quick-capture".into())
            .role(Role::Button)
            .map(|el| ui::keyboard_control(el, p))
            .map(|el| Stops::attach(stops, Item::QuickCapture, el))
            .aria_label("Quick Capture")
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py(px(7.))
            .mb_1()
            .rounded_md()
            .cursor_pointer()
            .hover(move |s| s.bg(p.line))
            .child(icon("plus", p.muted))
            .child("Quick Capture")
            .on_click(cx.listener(|b, _, w, cx| {
                if matches!(b.editors.panel(), Some(Panel::Pages)) {
                    b.editors.close_panel();
                    b.focus.focus(w, cx);
                    cx.notify();
                }
                w.dispatch_action(Box::new(capture::QuickCapture), cx);
            }))
    }

    pub(super) fn utilities(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        self.utilities_with(None, p, cx)
    }

    fn utilities_with(&self, stops: Option<&Stops>, p: Palette, cx: &mut Context<Self>) -> Div {
        let links = div().mt_2().pt_2().border_t_1().border_color(p.line);
        #[cfg(any(windows_menu, not(target_os = "macos")))]
        let links = links.child(self.capture_link(stops, p, cx));
        links.children(
            Page::UTILITIES
                .into_iter()
                .map(|page| self.page_button(page, true, stops, p, cx)),
        )
    }

    pub(super) fn sidebar(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        SidebarView {
            board: cx.entity(),
            palette: p,
        }
    }

    fn sidebar_content(&self, stops: &Stops, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let stops = Some(stops);
        div()
            .id("sidebar")
            .on_key_down(cx.listener(Self::sidebar_keys))
            .flex()
            .flex_col()
            .min_h_0()
            .w(px(SIDEBAR_WIDTH))
            .flex_shrink_0()
            .bg(p.wash)
            .p_2()
            .pt_4()
            .border_r_1()
            .border_color(p.line)
            .child(
                div()
                    .id("sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .when_some(stops, |s, stops| s.track_scroll(&stops.scroll))
                    .child(self.primary_links_with(stops, p, cx))
                    .child(
                        div()
                            .id("manage-projects")
                            .role(Role::Button)
                            .map(|el| ui::keyboard_control(el, p))
                            .map(|el| Stops::attach(stops, Item::CreateBoard, el))
                            .aria_label("Create a board")
                            .cursor_pointer()
                            .mt_4()
                            .p_2()
                            .text_detail()
                            .text_color(p.muted)
                            .rounded_md()
                            .hover(move |s| s.bg(p.line))
                            .flex()
                            .justify_between()
                            .items_center()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Boards")
                            .child(
                                // Own size: a glyph used as an icon.
                                div().text_size(px(16.)).line_height(px(16.)).child("＋"),
                            )
                            .tooltip(planning::hint("Create a board"))
                            .on_click(cx.listener(|this, e: &ClickEvent, w, cx| {
                                this.new_board(
                                    String::new(),
                                    Default::default(),
                                    e.position(),
                                    w,
                                    cx,
                                )
                            })),
                    )
                    .child(self.project_links_with(None, stops, p, cx))
                    .when(self.planner.projects().iter().any(|b| b.archived), |s| {
                        s.child(
                            div()
                                .id("archives")
                                .role(Role::Button)
                                .map(|el| ui::keyboard_control(el, p))
                                .map(|el| Stops::attach(stops, Item::Archives, el))
                                .aria_label("Archived boards")
                                .cursor_pointer()
                                .p_2()
                                .text_detail()
                                .text_color(p.muted)
                                .child("Archived…")
                                .anchor_source(&self.editors.anchors, "archives", Hang::Control)
                                .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                                    this.open(Panel::Boards(None), e.position(), cx)
                                })),
                        )
                    }),
            )
            .child(self.utilities_with(stops, p, cx))
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn calendar_disclosure_survives_reopening_the_board() {
    let dir = tempfile::tempdir().unwrap();
    let db = Workspace::open(dir.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    for expanded in [true, false, true] {
        let win = app.add_window(|w, cx| Board::new(db.clone(), vec![], vec![], false, w, cx));
        win.update(&mut app, |b, _, cx| {
            assert!(b.page == Page::Horizons);
            assert_eq!(b.calendar_expanded, expanded);
            b.toggle_calendar(cx);
            assert_eq!(b.calendar_expanded, !expanded);
        })
        .unwrap();
    }
}

#[cfg(test)]
#[core::prelude::v1::test]
fn navigation_groups_planning_scales_and_secondary_views() {
    assert_eq!(
        Page::PRIMARY.map(Page::title),
        ["Backlog", "Horizons", "Calendar"]
    );
    assert_eq!(
        Page::CALENDAR.map(Page::title),
        ["Day", "Week", "Month", "Year", "Agenda"]
    );
    assert!(
        Page::CALENDAR
            .iter()
            .all(|page| page.parent() == Page::CalendarGrid)
    );
    assert!(Page::Trash.parent() == Page::Settings);
    assert_eq!(Page::UTILITIES.map(Page::title), ["Completed", "Settings"]);
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn go_to_today_preserves_scale_and_moves_every_view() {
    let dir = tempfile::tempdir().unwrap();
    let today = today_date();
    let other = today - Duration::days(400);
    let db = Workspace::open(dir.path(), false, today).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    win.update(&mut app, |b, w, cx| {
        b.periods.fill(other);
        for page in [
            Page::CalendarGrid,
            Page::Day,
            Page::Week,
            Page::Month,
            Page::Year,
        ] {
            b.selected = other;
            b.periods.fill(other);
            b.navigate_to(page, w, cx);
            b.go_to_today(w, cx);
            assert!(b.page == page);
            assert_eq!(b.selected, today);
            assert_eq!(b.periods, [today; 5]);
        }
        b.selected = other;
        b.periods.fill(other);
        b.navigate_to(Page::Agenda, w, cx);
        b.go_to_today(w, cx);
        assert!(b.page == Page::Agenda);
        assert_eq!(b.selected, other);
        assert_eq!(b.periods, [other; 5]);

        b.navigate_to(Page::Horizons, w, cx);
        b.go_to_today(w, cx);
        assert!(b.page == Page::Horizons);
        assert_eq!(b.periods, [today; 5]);
        assert_eq!(b.selected, today);
    })
    .unwrap();
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn toolbar_and_sidebar_skip_unavailable_actions() {
    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
    fn activate(cx: &mut VisualTestContext, tabs: usize, key: &'static str) {
        for _ in 0..tabs {
            cx.simulate_keystrokes("tab");
            draw(cx);
        }
        cx.simulate_keystrokes(key);
        cx.update(|w, cx| {
            w.dispatch_event(
                PlatformInput::KeyUp(KeyUpEvent {
                    keystroke: Keystroke::parse(key).unwrap(),
                }),
                cx,
            );
        });
        draw(cx);
    }

    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let (items, mut projects) = db.read_snapshot(true).unwrap();
    let task = items.iter().find(|item| !item.done).unwrap().id;
    for project in &mut projects {
        project.archived = true;
    }
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db, items, projects, true, w, cx);
        b.calendar_expanded = false;
        b
    });
    let reset = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| board.update(cx, |b, _| b.editors.close_panel()));
        draw(cx);
        // Closing the panel returns focus to its opener; start from the board.
        cx.update(|w, cx| board.update(cx, |b, cx| b.focus.focus(w, cx)));
        draw(cx);
    };
    // From either toolbar, Go to date and Search come before New task.
    for width in [560., 1180.] {
        cx.simulate_resize(size(px(width), px(680.)));
        reset(cx);
        activate(cx, 4, "enter");
        cx.update(|_, cx| {
            assert!(matches!(
                board.read(cx).editors.panel(),
                Some(Panel::Task(_))
            ))
        });
    }
    // The sidebar follows the toolbar as one stop, at the current page. Arrows
    // go on past Calendar and its disclosure to "Create a board".
    let choose = |cx: &mut VisualTestContext, downs: usize, key: &'static str| {
        reset(cx);
        for _ in 0..5 {
            cx.simulate_keystrokes("tab");
            draw(cx);
        }
        for _ in 0..downs {
            cx.simulate_keystrokes("down");
            draw(cx);
        }
        activate(cx, 0, key);
    };
    choose(cx, 3, "enter");
    cx.update(|_, cx| {
        assert!(matches!(
            board.read(cx).editors.panel(),
            Some(Panel::NewBoard(..))
        ))
    });
    choose(cx, 4, "space");
    cx.update(|_, cx| {
        assert!(matches!(
            board.read(cx).editors.panel(),
            Some(Panel::Boards(None))
        ))
    });
    reset(cx);
    board.update(cx, |b, cx| b.write(Change::Complete(task, true), cx));
    draw(cx);
    activate(cx, 4, "enter");
    cx.update(|_, cx| {
        assert!(matches!(
            board.read(cx).editors.panel(),
            Some(Panel::UndoHistory(_))
        ))
    });
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn go_to_date_moves_every_view_and_opens_day_from_undated_pages() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    let project = projects[0].id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, projects, true, w, cx));
    let date = today_date() + Duration::days(40);
    for (from, to) in [
        (Page::Horizons, Page::Horizons),
        (Page::Day, Page::Day),
        (Page::Week, Page::Week),
        (Page::Month, Page::Month),
        (Page::Year, Page::Year),
        (Page::CalendarGrid, Page::CalendarGrid),
        (Page::Agenda, Page::Day),
        (Page::Inbox, Page::Day),
        (Page::Completed, Page::Day),
        (Page::Project(project), Page::Day),
    ] {
        board.update_in(cx, |b, w, cx| {
            b.page = from;
            b.selected = today_date();
            b.periods.fill(today_date());
            b.go_to_date(date, w, cx);
            assert!(b.page == to, "{}", from.title());
            assert_eq!(b.selected, date);
            assert_eq!(b.periods, [date; 5]);
        });
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn header_button_picks_a_date_for_every_view() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    let click = |cx: &mut VisualTestContext, id: &'static str| {
        let target = cx.debug_bounds(id).unwrap();
        cx.simulate_click(target.center(), Modifiers::default());
        draw(cx);
    };
    let old = NaiveDate::from_ymd_opt(2026, 9, 15).unwrap();
    let picked = NaiveDate::from_ymd_opt(2026, 9, 20).unwrap();
    board.update(cx, |b, cx| {
        b.guide = false;
        b.sidebar = false;
        b.page = Page::Horizons;
        b.periods[Horizon::Today as usize] = old;
        cx.notify();
    });
    for (width, height) in [(480., 440.), (1440., 900.)] {
        cx.simulate_resize(size(px(width), px(height)));
        draw(cx);
        let button = cx.debug_bounds("go-to-date").unwrap();
        assert!(button.left() >= px(0.) && button.right() <= px(width));
        assert!(cx.debug_bounds("header-new-task").unwrap().right() <= px(width));
    }

    // A column that has ended names the period on its Add button.
    assert!(cx.debug_bounds("inline-add-ended-Today").is_some());

    click(cx, "go-to-date");
    let panel = cx.debug_bounds("property-panel").unwrap();
    assert!(panel.top() > cx.debug_bounds("go-to-date").unwrap().bottom());
    click(cx, "pick-2026-09-20");
    board.update(cx, |b, cx| {
        assert!(b.page == Page::Horizons && b.editors.panel().is_none());
        assert_eq!(b.periods, [picked; 5]);
        assert_eq!(b.selected, picked);
        // Moving one column afterwards leaves the others alone.
        b.periods[Horizon::Week as usize] = picked + Duration::weeks(1);
        cx.notify();
    });
    draw(cx);
    click(cx, "go-to-date");
    click(cx, "date-shortcut-Today");
    board.update(cx, |b, _| assert_eq!(b.periods, [today_date(); 5]));
    assert!(cx.debug_bounds("inline-add-ended-Today").is_none());

    // Unsaved text in an inline field is kept as a draft.
    click(cx, "inline-add-Today-0");
    cx.simulate_input("Half typed");
    draw(cx);
    board.update_in(cx, |b, w, cx| b.go_to_date(picked, w, cx));
    draw(cx);
    board.update(cx, |b, cx| assert_eq!(b.draft_count(cx), 1));

    board.update_in(cx, |b, w, cx| b.navigate_to(Page::Inbox, w, cx));
    draw(cx);
    click(cx, "go-to-date");
    click(cx, "date-shortcut-Today");
    board.update(cx, |b, _| assert!(b.page == Page::Day));

    board.update_in(cx, |b, w, cx| b.navigate_to(Page::Settings, w, cx));
    draw(cx);
    assert!(cx.debug_bounds("go-to-date").is_none());
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn columns_follow_midnight_from_any_day_of_the_current_period() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    let today = today_date();
    // Pretend the window was last drawn 40 days ago, after a jump to the
    // day before that.
    let last = today - Duration::days(40);
    let jumped = last - Duration::days(1);
    board.update(cx, |b, cx| {
        b.last_day = last;
        b.periods.fill(jumped);
        b.selected = jumped;
        cx.notify();
    });
    cx.update(|w, cx| w.draw(cx).clear(cx));
    board.update(cx, |b, _| {
        for lane in [Horizon::Week, Horizon::Month, Horizon::Year] {
            let expected = if lane.start(jumped) == lane.start(last) {
                today
            } else {
                jumped
            };
            assert_eq!(b.periods[lane as usize], expected, "{}", lane.title());
        }
        assert_eq!(b.periods[Horizon::Today as usize], jumped);
        assert_eq!(b.selected, jumped);
    });
}
