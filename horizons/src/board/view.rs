use super::*;

impl Board {
    fn lane_shortcuts(&self, width: f32, count: usize, p: Palette, cx: &mut Context<Self>) -> Div {
        // The underline represents the viewport, including partial columns during a swipe.
        let total = Horizon::BOARD.len() as f32;
        let lane_width = width.max(1.) / count as f32;
        let first =
            (-f32::from(self.lanes.scroll.offset().x) / lane_width).clamp(0., total - count as f32);
        div().px_2().bg(p.paper).child(
            div()
                .relative()
                .flex()
                .items_center()
                .py_1()
                .children(Horizon::BOARD.map(|lane| {
                    let center = lane as usize as f32 + 0.5;
                    div()
                        .id(("jump-lane", lane as usize))
                        .role(Role::Button)
                        .map(|el| ui::keyboard_control(el, p))
                        .aria_label(format!("Show the {} column", calendar::name(lane)))
                        .debug_selector(|| format!("jump-{}", calendar::name(lane)))
                        .flex_1()
                        .text_center()
                        .text_body()
                        .rounded_md()
                        .cursor_pointer()
                        .py_1()
                        .text_color(p.muted)
                        .when((first..first + count as f32).contains(&center), |s| {
                            s.text_color(p.ink).font_weight(FontWeight::SEMIBOLD)
                        })
                        .hover(move |s| s.bg(p.wash).text_color(p.ink))
                        .child(calendar::name(lane))
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.reveal_lane(lane);
                            cx.notify()
                        }))
                }))
                .child(
                    div()
                        .debug_selector(|| "visible-lanes".into())
                        .absolute()
                        .bottom_0()
                        .left(relative(first / total))
                        .w(relative(count as f32 / total))
                        .h(px(2.))
                        .rounded_full()
                        .bg(p.accent),
                ),
        )
    }

    fn prepare_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> NaiveDate {
        if self.selection.page != Some(self.page) {
            self.selection = selection::Selection {
                page: Some(self.page),
                ..Default::default()
            };
        }
        self.prepare_details(window, cx);
        self.focus_refused_date(window, cx);
        if self.editors.inspector.is_some()
            && !matches!(
                self.editors.panel,
                Some(
                    Panel::Field(..)
                        | Panel::When(..)
                        | Panel::InspectMenu(..)
                        | Panel::ConfirmDelete(_)
                        | Panel::Task(_)
                )
            )
            && !self.editors.focus.popover(cx).contains_focused(window, cx)
        {
            self.focus.focus(window, cx);
        }
        let day = today_date();
        if self.last_day != day {
            // A column showing yesterday's period follows today, whichever
            // of its days was picked.
            for lane in Horizon::BOARD {
                let date = &mut self.periods[lane as usize];
                if lane.start(*date) == lane.start(self.last_day) {
                    *date = day
                }
            }
            if self.selected == self.last_day {
                self.selected = day
            }
            self.last_day = day;
        }
        self.sync_calendars(window, cx);
        self.finish_timeline_reveal();
        self.hold_timeline_time();
        self.sync_capture(window, cx);
        self.sync_confirmation_focus(window, cx);
        self.sync_focus(window, cx);
        if self.editors.full.is_none()
            && self.editors.note_editor.is_none()
            && self.editors.panel.is_none()
            // The shortcut recorder takes focus before it is first drawn.
            && self.tools.recorder.is_none()
        {
            self.recover_focus(window, cx);
        }

        day
    }

    fn footer_summary(&self, day: NaiveDate) -> String {
        match self.page {
            Page::Day if self.selected == day => String::new(),
            Page::Inbox => match self.backlog_count() {
                1 => "1 task in Backlog".to_owned(),
                n => format!("{n} tasks in Backlog"),
            },
            Page::Settings | Page::Trash => {
                if self.demo {
                    "Demo profile".to_string()
                } else {
                    "Personal profile".to_string()
                }
            }
            Page::Project(id) => {
                let open = self
                    .planner
                    .items()
                    .iter()
                    .filter(|i| i.project == Some(id) && !i.done)
                    .count();
                format!("{open} open on this board")
            }
            Page::Agenda => {
                let count = self
                    .planner
                    .items()
                    .iter()
                    .filter(|i| agenda::upcoming_date(i, day).is_some())
                    .count();
                if count == 1 {
                    "1 upcoming task".into()
                } else {
                    format!("{count} upcoming tasks")
                }
            }
            Page::Completed => {
                format!(
                    "{} completed",
                    self.planner.items().iter().filter(|i| i.done).count()
                )
            }
            Page::Horizons
            | Page::CalendarGrid
            | Page::Week
            | Page::Month
            | Page::Year
            | Page::Day => {
                let progress = agenda::plan_workload(self.planner.items(), day).progress;
                let done = progress.completed;
                match progress.total {
                    0 => "Nothing planned today".to_string(),
                    total => format!("{done} of {total} done today"),
                }
            }
        }
    }

    fn header(
        &self,
        sidebar_visible: bool,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .items_center()
            .px(if window.viewport_size().width < px(580.) {
                px(8.)
            } else {
                px(20.)
            })
            .py_2()
            .border_b_1()
            .border_color(p.line)
            .flex_shrink_0()
            .gap_2()
            .child(self.navigation(p, window, cx).relative().map(|s| {
                if let Some(panel @ Panel::Pages) = &self.editors.panel {
                    s.child(
                        div()
                            .absolute()
                            .left_0()
                            .top(relative(1.))
                            .child(self.popover(panel, p, window, cx)),
                    )
                } else {
                    s
                }
            }))
            .when(sidebar_visible, |s| {
                s.child(
                    div()
                        .id("page-title")
                        .role(Role::Heading)
                        .aria_label(self.page_label())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_title()
                        .min_w_0()
                        .truncate()
                        .child(self.page_label()),
                )
            })
            .when(!matches!(self.page, Page::Settings | Page::Trash), |s| {
                s.child(self.go_to_date_button(p, window, cx))
            })
            .when(self.demo, |s| {
                s.child(
                    div()
                        .text_caption()
                        .text_color(p.muted)
                        .bg(p.wash)
                        .px_2()
                        .rounded_md()
                        .child("Demo"),
                )
            })
            .child(div().flex_1())
            .child(div().relative().child(self.search_button(p, cx)).map(|s| {
                if let Some(panel @ Panel::Search(None, _)) = &self.editors.panel {
                    s.child(
                        div()
                            .absolute()
                            .right_0()
                            .top(relative(1.))
                            .child(self.popover(panel, p, window, cx)),
                    )
                } else {
                    s
                }
            }))
            .child(self.undo_button(p, window, cx))
            .child(self.new_button(window.viewport_size().width < px(540.), p, cx))
    }

    fn undo_button(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("undo")
            .map(|el| {
                if self.planner.can_undo() {
                    ui::keyboard_control(el, p)
                        .role(Role::Button)
                        .aria_label("Undo history")
                        .tooltip(planning::hint(shortcuts::UNDO_HINT))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.wash))
                        .on_click(cx.listener(|this, _, w, cx| this.show_history(w, cx)))
                } else {
                    el.role(Role::Label)
                        .aria_label("Undo unavailable")
                        .aria_value("Undo unavailable")
                        .tooltip(planning::hint("Nothing to undo"))
                        .opacity(0.45)
                }
            })
            .py_1()
            .rounded_md()
            .text_color(p.muted)
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .child(icon("undo-2", p.muted))
            .when(window.viewport_size().width >= px(620.), |s| {
                s.child("Undo").when(self.planner.can_undo(), |s| {
                    s.child(icon("chevron-down", p.muted).size(px(12.)))
                })
            })
            .debug_selector(|| "undo-history".into())
    }

    // The sidebar and the current page, between the header and the footer.
    fn main_area(
        &mut self,
        sidebar_visible: bool,
        width: f32,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .when(sidebar_visible, |s| s.child(self.sidebar(p, cx)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(self.page_body(
                        div().flex().flex_1().min_h_0().min_w_0(),
                        width,
                        p,
                        window,
                        cx,
                    )),
            )
    }

    // No wildcard arm: a new page must say what it shows.
    fn page_body(
        &mut self,
        slot: Div,
        width: f32,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        match self.page {
            Page::Agenda | Page::Completed => slot.child(self.daily_page(p, cx)),
            Page::Settings | Page::Trash => slot.child(self.tools_page(p, cx)),
            Page::Project(id) => slot.child(self.project_page(id, p, window, cx)),
            Page::Day => slot.child(self.hours_page(p, window, cx)),
            Page::Inbox => slot.child(self.backlog_page(p, window, cx)),
            Page::Year => slot.child(self.months_page(p, window, cx)),
            Page::Week | Page::Month => slot.child(self.planner_page(p, window, cx)),
            Page::CalendarGrid => slot.child(self.calendar_page(p, window, cx)),
            Page::Horizons => slot.child(self.horizons_page(width, p, window, cx)),
        }
    }

    fn horizons_page(
        &self,
        width: f32,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let lane_count = visible_lanes(width);
        let compact_board = lane_count < Horizon::BOARD.len();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .when(!compact_board, |s| {
                s.child(
                    img(self.sky.clone())
                        .w_full()
                        .h(px(if workspace_size(window).height < px(610.) {
                            64.
                        } else {
                            100.
                        }))
                        .flex_shrink_0()
                        .object_fit(ObjectFit::Fill),
                )
            })
            .when(compact_board, |s| {
                s.child(self.lane_shortcuts(width, lane_count, p, cx))
            })
            .child(
                div()
                    .id("board")
                    .track_scroll(&self.lanes.scroll)
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_x_scroll()
                    .children(
                        Horizon::BOARD
                            .into_iter()
                            .map(|lane| self.lane(lane, lane_count, p, window, cx)),
                    ),
            )
    }

    fn status_footer(
        &self,
        summary: String,
        draft_count: usize,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .items_center()
            .justify_between()
            .px_4()
            .py_1()
            .gap_3()
            .flex_shrink_0()
            .text_color(p.muted)
            .text_detail()
            .border_t_1()
            .border_color(p.line)
            .when(self.error.is_none(), |s| match self.date_help(window, cx) {
                // Date help takes the summary's place while a date is being typed.
                Some(help) => s.child(date_help::help_line(help, p)),
                None => s.when(!summary.is_empty(), |s| {
                    s.child(ui::readable(div(), "summary", summary))
                }),
            })
            .when_some(self.error.clone(), |s, error| {
                let line = div().flex_1().min_w_0().text_color(p.accent);
                s.child(ui::readable(line, "error", error))
            })
            .when(draft_count > 0, |s| {
                s.child(
                    div()
                        .id("drafts")
                        .role(Role::Button)
                        .map(|el| ui::keyboard_control(el, p))
                        .aria_label("Review drafts")
                        .debug_selector(|| "drafts".into())
                        .cursor_pointer()
                        .text_color(p.accent)
                        .child(format!("Drafts ({draft_count})"))
                        .on_click(
                            cx.listener(|b, _, _, cx| b.review_drafts(drafts::Review::Browse, cx)),
                        ),
                )
            })
            .when(self.busy(), |s| {
                s.child(ui::readable(div(), "saving", "Saving…"))
            })
            .child(
                self.action("Shortcuts", p, cx, |b, _, cx| {
                    b.selection.help = !b.selection.help;
                    cx.notify()
                })
                .debug_selector(|| "shortcuts-button".into())
                .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default()),
            )
    }

    // Everything drawn over the page, lowest first.
    fn with_overlays(
        &self,
        workspace: Div,
        day: NaiveDate,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        workspace
            .when(
                self.editors.panel.is_none() && self.editors.full.is_none() && !self.busy(),
                |s| {
                    s.when_some(self.move_notice.as_ref(), |s, (id, _)| {
                        s.child(self.moved_notice(*id, day, p, cx))
                    })
                },
            )
            .when(self.selection.help, |s| {
                s.child(self.shortcut_help(p, window, cx))
            })
            .when_some(self.editors.full.as_ref(), |s, (id, d)| {
                s.child(self.document(self.item(*id), d, p, window, cx))
            })
            .when(
                self.details_changed(cx)
                    || (self.editors.full.is_none() && self.has_deadline_draft(cx))
                    || (self.editors.full.is_some() && self.editors.panel.is_some()),
                |s| s.child(div().absolute().inset_0().occlude()),
            )
            .when_some(self.editors.inspector.as_ref(), |s, inspector| {
                s.child(self.popover(inspector, p, window, cx))
                    .child(deferred(div().absolute().inset_0().occlude()).with_priority(2))
            })
            .when_some(self.editors.panel.as_ref(), |s, panel| {
                if panel.renders_at_control() || self.detail_picker(window).is_some() {
                    // These menus render at their controls.
                    s
                } else if let Panel::NewBoard(name, draft) = panel {
                    s.child(self.chooser(name, draft, p, window, cx))
                } else {
                    s.child(self.popover(panel, p, window, cx))
                }
            })
    }

    pub(super) fn moved_label(&self, id: i64, day: NaiveDate) -> String {
        let item = self.item(id);
        if item.in_backlog(day) {
            "Backlog".into()
        } else {
            planning::item_when(item, day)
        }
    }

    fn moved_notice(&self, id: i64, day: NaiveDate, p: Palette, cx: &mut Context<Self>) -> Div {
        let label = self.moved_label(id, day);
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
                    .text_body()
                    .child(ui::readable(
                        div(),
                        "move-notice",
                        format!("Moved to {label}"),
                    ))
                    .child(
                        self.action("View", p, cx, move |b, _, cx| b.view_moved(id, cx))
                            .text_color(p.accent),
                    )
                    .child(
                        self.action("Undo", p, cx, |b, _, cx| b.undo_last(cx))
                            .text_color(p.accent),
                    ),
            )
    }
}

impl Board {
    /// Shows the keyboard ring from the next key press. Holding Cmd or Ctrl makes a
    /// command, which leaves the ring as it is.
    ///
    /// Keys are intercepted because a key binding, such as Tab's, keeps them from
    /// key listeners.
    pub(super) fn watch_keys_for_ring(window: &Window, cx: &mut Context<Self>) {
        let board = cx.weak_entity();
        let own = window.window_handle();
        cx.intercept_keystrokes(move |event, window, cx| {
            let key = &event.keystroke;
            if window.window_handle() == own
                && !key.is_modifier_key()
                && !key.modifiers.platform
                && !key.modifiers.control
            {
                board.update(cx, |b, cx| b.set_keyboard_ring(true, cx)).ok();
            }
        })
        .detach();
    }

    fn set_keyboard_ring(&mut self, on: bool, cx: &mut Context<Self>) {
        // GPUI redraws by itself only when the kind of input changes.
        if self.keyboard_ring != on {
            self.keyboard_ring = on;
            cx.notify();
        }
    }

    fn render_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = Palette::new(theme::is_dark(window, cx)).with_ring(self.keyboard_ring);
        if self.problem_report.is_open() && self.drafts.review.is_none() {
            return self.problem_report_page(window, p, cx);
        }
        if let Some(reason) = self.operations.recovery() {
            return self.recovery_page(reason, p, cx);
        }
        if self.drafts.review.is_some() {
            return self.draft_page(window, p, cx);
        }
        let day = self.prepare_view(window, cx);
        let draft_count = self.draft_count(cx);
        let sidebar_visible = sidebar_visible(window, self.sidebar);
        let width = content_width(window, self.sidebar);
        if self.page == Page::Horizons {
            self.align_lanes(width);
        }
        let summary = self.footer_summary(day);
        let root = div();
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let root = self.with_menu(root, window, cx);
        // Forget the last press before the control under a new one claims it.
        let (mouse, keyboard) = (self.editors.anchors.clone(), self.editors.anchors.clone());
        let workspace = root
            .track_focus(&self.focus)
            .capture_key_down(move |_, _, _| keyboard.forget_press())
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        window.on_mouse_event(move |_: &MouseDownEvent, phase, _, _| {
                            if phase == DispatchPhase::Capture {
                                mouse.forget_press();
                            }
                        });
                    },
                )
                .absolute(),
            )
            .when(self.selection.help, |s| {
                s.capture_key_down(cx.listener(|b, e: &KeyDownEvent, _, cx| {
                    if e.keystroke.key == "escape" {
                        cx.stop_propagation();
                        b.dismiss_shortcuts(cx);
                    }
                }))
            })
            .when(
                matches!(
                    self.editors.panel,
                    Some(Panel::Task(_) | Panel::When(..) | Panel::Field(Field::Deadline(_), _))
                ),
                |s| s.capture_key_down(cx.listener(Self::schedule_keys)),
            )
            .when(self.editors.confirmation.is_some(), |s| {
                s.capture_key_down(cx.listener(Self::confirmation_keys))
            })
            .on_key_down(cx.listener(Self::keys))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.paper)
            .text_color(p.ink)
            .text_body()
            .child(self.header(sidebar_visible, p, window, cx))
            .when(
                !self.selection.ids.is_empty() && self.editors.panel.is_none(),
                |s| s.child(self.batch_bar(p, cx)),
            )
            .when(
                self.guide && self.editors.panel.is_none() && !self.busy(),
                |s| s.child(self.start_guide(p, cx)),
            )
            .child(self.main_area(sidebar_visible, width, p, window, cx))
            .child(self.status_footer(summary, draft_count, p, window, cx));
        let workspace = self.with_overlays(workspace, day, p, window, cx);
        #[cfg(windows_menu)]
        let workspace = self
            .with_windows_title(div().size_full().flex().flex_col(), p, window, cx)
            .child(workspace.flex_1().min_h_0());
        workspace
    }
}

impl Render for Board {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.render_page(window, cx);
        self.announce_error(cx);
        let page = page.child(self.live_region());
        let board = cx.weak_entity();
        // A window listener sees presses that an overlay would hide from elements.
        // It comes first, before any that stops the event.
        div()
            .size_full()
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                board
                                    .update(cx, |b, cx| b.set_keyboard_ring(false, cx))
                                    .ok();
                            }
                        });
                    },
                )
                .absolute(),
            )
            .child(page)
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn lane_indicator_tracks_partial_horizontal_scroll() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    cx.simulate_resize(size(px(560.), px(680.)));
    cx.update(|w, cx| w.draw(cx).clear(cx));

    // Half a lane into a two-lane viewport: midpoint of Day to midpoint of Month.
    board.update(cx, |b, cx| {
        b.lanes.scroll.set_offset(point(px(-140.), px(0.)));
        cx.notify();
    });
    cx.update(|w, cx| w.draw(cx).clear(cx));
    let line = cx.debug_bounds("visible-lanes").unwrap();
    let day = cx.debug_bounds("jump-Day").unwrap();
    let month = cx.debug_bounds("jump-Month").unwrap();
    assert!((line.left() - day.center().x).abs() <= px(1.));
    assert!((line.right() - month.center().x).abs() <= px(1.));
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn breakpoint_matrix_keeps_primary_controls_in_view() {
    let root = tempfile::tempdir().unwrap();
    // August 2026 occupies six Monday-first calendar rows.
    let day = NaiveDate::from_ymd_opt(2026, 8, 15).unwrap();
    let db = Workspace::open(root.path(), true, day).unwrap();
    let (mut items, projects) = db.read_snapshot(true).unwrap();
    let project = projects[0].id;
    for task in &mut items {
        task.title =
            "研究計画の確認と修正 · Review the detailed plan for the next quarter ".repeat(2);
    }
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, projects, true, w, cx));
    for theme in [theme::Choice::Light, theme::Choice::Dark] {
        cx.update(|_, cx| theme.apply(cx));
        for width in [
            480, 560, 719, 720, 721, 899, 900, 901, 1179, 1180, 1181, 1440,
        ] {
            let height = if width == 480 {
                440
            } else if width == 1440 {
                900
            } else {
                680
            };
            let viewport = size(px(width as f32), px(height as f32));
            cx.simulate_resize(viewport);
            for page in [
                Page::Horizons,
                Page::Day,
                Page::CalendarGrid,
                Page::Project(project),
            ] {
                cx.update(|w, cx| {
                    board.update(cx, |b, cx| {
                        b.page = page;
                        b.selected = day;
                        cx.notify();
                    });
                    w.draw(cx).clear(cx)
                });
                let button = cx.debug_bounds("header-new-task").unwrap();
                assert!(
                    button.left() >= px(0.)
                        && button.right() <= viewport.width
                        && button.size.width > px(0.),
                    "{} at {width}",
                    page.title()
                );
                if page == Page::Day {
                    assert!(cx.debug_bounds("day-timeline").unwrap().size.height >= px(60.));
                }
            }
        }
    }
    cx.simulate_resize(size(px(480.), px(440.)));
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.open(
                Panel::Inspect(b.planner.items()[0].id, None),
                point(px(12.), px(12.)),
                cx,
            )
        });
        w.draw(cx).clear(cx);
        w.draw(cx).clear(cx)
    });
    let details = cx.debug_bounds("details-panel").unwrap();
    assert!(details.top() >= cx.debug_bounds("header-new-task").unwrap().bottom());
    assert!(details.bottom() <= cx.debug_bounds("shortcuts-button").unwrap().top());
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn overview_expand_opens_today_only_for_the_current_date() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(root.path(), false, day).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    for width in [480., 600., 1180.] {
        cx.simulate_resize(size(px(width), px(680.)));
        draw(cx);
        let button = cx.debug_bounds("expand-today").unwrap();
        assert!(button.right() <= cx.debug_bounds("inline-add-Today-0").unwrap().right());
        assert!(button.size.height <= px(34.));
    }
    board.update(cx, |b, cx| {
        b.periods[Horizon::Today as usize] = day + Duration::days(1);
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("expand-today").is_none());
    board.update(cx, |b, cx| {
        b.periods[Horizon::Today as usize] = day;
        cx.notify();
    });
    draw(cx);
    let button = cx.debug_bounds("expand-today").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    board.update(cx, |b, _| assert!(b.page == Page::Day && b.selected == day));
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn toolbar_popovers_stay_below_controls_on_resize() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, projects, true, w, cx));
    for search in [false, true] {
        cx.update(|w, cx| {
            board.update(cx, |b, cx| {
                b.sidebar = false;
                let at = point(px(80.), px(20.));
                if search {
                    b.search(None, at, w, cx);
                } else {
                    b.open(Panel::Pages, at, cx);
                }
            })
        });
        for (width, height) in [(1440., 900.), (480., 440.)] {
            cx.simulate_resize(size(px(width), px(height)));
            cx.update(|w, cx| {
                w.draw(cx).clear(cx);
                w.draw(cx).clear(cx);
            });
            let panel = cx.debug_bounds("property-panel").unwrap();
            let button = cx.debug_bounds("header-new-task").unwrap();
            assert!(panel.top() > button.bottom(), "{panel:?} {button:?}");
            assert!(panel.bottom() <= px(height), "{panel:?}");
            assert!(
                panel.left() >= px(0.) && panel.right() <= px(width),
                "{panel:?}"
            );
            if search && width > 1000. {
                assert!(panel.left() > px(width / 2.), "{panel:?}");
            }
        }
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn new_task_and_context_menus_keep_the_toolbar_clear() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    let id = items[0].id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, projects, true, w, cx));
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.simulate_resize(size(px(480.), px(440.)));
    draw(cx);
    let button = cx.debug_bounds("header-new-task").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    for (width, height) in [(480., 440.), (1440., 900.)] {
        cx.simulate_resize(size(px(width), px(height)));
        draw(cx);
        let panel = cx.debug_bounds("property-panel").unwrap();
        let button = cx.debug_bounds("header-new-task").unwrap();
        assert!(panel.top() > button.bottom(), "{panel:?} {button:?}");
        assert!(panel.bottom() <= px(height));
        assert!(panel.right() >= button.center().x && panel.right() <= px(width));
    }
    cx.simulate_keystrokes("escape");
    cx.simulate_resize(size(px(480.), px(440.)));
    draw(cx);
    assert!(cx.debug_bounds("property-panel").is_none());
    cx.simulate_keystrokes("cmd-n");
    draw(cx);
    let panel = cx.debug_bounds("property-panel").unwrap();
    assert!(panel.top() > button.bottom() && panel.right() >= button.center().x);
    cx.simulate_keystrokes("escape");
    for y in [52., 420.] {
        board.update(cx, |b, cx| {
            b.open(Panel::Menu(id), point(px(60.), title_height() + px(y)), cx)
        });
        draw(cx);
        let menu = cx.debug_bounds("property-panel").unwrap();
        assert!(menu.top() > cx.debug_bounds("header-new-task").unwrap().bottom());
        assert!(menu.bottom() <= px(440.));
    }
}
