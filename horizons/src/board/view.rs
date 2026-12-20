use super::*;

impl Board {
    fn prepare_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> NaiveDate {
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
        self.sync_calendars(window, cx);
        self.sync_capture(day, window, cx);
        if self.full.is_none()
            && self.note_editor.is_none()
            && self.panel.is_none()
            && !self.focus.is_focused(window)
            && !self.capture.read(cx).focus_handle(cx).is_focused(window)
        {
            self.focus.focus(window, cx);
        }

        day
    }
}

impl Render for Board {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let day = self.prepare_view(window, cx);
        let dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let p = Palette::new(dark);
        let sidebar_visible = self.sidebar && window.viewport_size().width >= px(SIDEBAR_MIN);
        let lane_count = visible_lanes(
            f32::from(window.viewport_size().width)
                - if sidebar_visible { SIDEBAR_WIDTH } else { 0. },
        );
        let compact_board = lane_count < Horizon::BOARD.len();
        let summary = if self.page == Page::Inbox {
            match self.inbox_count() {
                1 => "1 unplanned task".to_owned(),
                n => format!("{n} unplanned tasks"),
            }
        } else if matches!(self.page, Page::Settings | Page::Trash) {
            if self.demo {
                "Demo profile".to_string()
            } else {
                "Personal profile".to_string()
            }
        } else if let Page::Project(id) = self.page {
            let open = self
                .items
                .iter()
                .filter(|i| i.project == Some(id) && !i.done)
                .count();
            format!("{open} open on this board")
        } else if self.page == Page::Upcoming {
            let count = self
                .items
                .iter()
                .filter(|i| !i.done && agenda::next_date(i).is_some_and(|d| d > day))
                .count();
            if count == 1 {
                "1 upcoming task".into()
            } else {
                format!("{count} upcoming tasks")
            }
        } else if self.page == Page::Completed {
            format!("{} completed", self.items.iter().filter(|i| i.done).count())
        } else {
            let today = self.items.iter().filter(|i| agenda::counts_today(i, day));
            let done = today.clone().filter(|i| i.done).count();
            match today.count() {
                0 => "No tasks due today".to_string(),
                total => format!("{done} of {total} done today"),
            }
        };
        let root = div();
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let root = self.with_menu(root, window, cx);
        let workspace = root
            .track_focus(&self.focus)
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
                    self.panel,
                    Some(Panel::Task(_) | Panel::When(..) | Panel::Field(Field::Deadline(_), _))
                ),
                |s| s.capture_key_down(cx.listener(Self::schedule_keys)),
            )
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
                    .py_2()
                    .border_b_1()
                    .border_color(p.line)
                    .flex_shrink_0()
                    .gap_2()
                    .child(self.navigation(p, window, cx))
                    .when(sidebar_visible, |s| {
                        s.child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(18.))
                                .child(self.page.title()),
                        )
                    })
                    .when(self.demo, |s| {
                        s.child(
                            div()
                                .text_xs()
                                .text_color(p.muted)
                                .bg(p.wash)
                                .px_2()
                                .rounded_md()
                                .child("Demo"),
                        )
                    })
                    .child(div().flex_1())
                    .child(self.search_button(p, cx))
                    .child(
                        div()
                            .id("undo")
                            .tooltip(planning::hint(shortcuts::UNDO_HINT))
                            .py_1()
                            .rounded_md()
                            .when(self.commands.can_undo(), |s| {
                                s.cursor_pointer().hover(move |s| s.bg(p.wash))
                            })
                            .text_color(p.muted)
                            .when(!self.commands.can_undo(), |s| s.opacity(0.45))
                            .px_2()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(icon("undo-2", p.muted))
                            .when(window.viewport_size().width >= px(620.), |s| {
                                s.child("Undo")
                                    .child(icon("chevron-down", p.muted).size(px(12.)))
                            })
                            .debug_selector(|| "undo-history".into())
                            .on_click(cx.listener(|this, _, w, cx| this.show_history(w, cx))),
                    )
                    .child(self.new_button(window.viewport_size().width < px(540.), p, cx)),
            )
            .when(
                !self.selection.ids.is_empty() && self.panel.is_none(),
                |s| s.child(self.batch_bar(p, cx)),
            )
            .when(self.guide && self.panel.is_none() && !self.busy, |s| {
                s.child(self.start_guide(p, cx))
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(sidebar_visible, |s| s.child(self.sidebar(p, cx)))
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
                                        .when(!compact_board, |s| {
                                            s.child(
                                                img(self.sky.clone())
                                                    .w_full()
                                                    .h(px(
                                                        if workspace_size(window).height < px(610.)
                                                        {
                                                            64.
                                                        } else {
                                                            100.
                                                        },
                                                    ))
                                                    .flex_shrink_0()
                                                    .object_fit(ObjectFit::Fill),
                                            )
                                        })
                                        .when(compact_board, |s| {
                                            s.child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .px_2()
                                                    .py_1()
                                                    .bg(p.wash)
                                                    .children(Horizon::BOARD.map(|lane| {
                                                        div()
                                                            .id(("jump-lane", lane as usize))
                                                            .debug_selector(|| {
                                                                format!(
                                                                    "jump-{}",
                                                                    calendar::name(lane)
                                                                )
                                                            })
                                                            .flex_1()
                                                            .text_center()
                                                            .text_sm()
                                                            .rounded_md()
                                                            .cursor_pointer()
                                                            .py_1()
                                                            .hover(move |s| {
                                                                s.bg(p.paper).text_color(p.accent)
                                                            })
                                                            .child(calendar::name(lane))
                                                            .on_click(cx.listener(
                                                                move |b, _, _, cx| {
                                                                    b.reveal_lane(lane);
                                                                    cx.notify()
                                                                },
                                                            ))
                                                    })),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id("board")
                                                .track_scroll(&self.horizon_scroll)
                                                .flex()
                                                .flex_1()
                                                .min_h_0()
                                                .overflow_x_scroll()
                                                .children(Horizon::BOARD.into_iter().map(|lane| {
                                                    self.lane(lane, lane_count, p, cx)
                                                })),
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
                    .px_4()
                    .py_1()
                    .gap_3()
                    .flex_shrink_0()
                    .text_color(p.muted)
                    .text_xs()
                    .border_t_1()
                    .border_color(p.line)
                    .when(self.error.is_none(), |s| s.child(summary))
                    .when_some(self.error.clone(), |s, error| {
                        s.child(div().flex_1().min_w_0().text_color(p.accent).child(error))
                    })
                    .when(self.busy, |s| s.child("Saving…"))
                    .child(
                        self.action("Shortcuts", p, cx, |b, _, cx| {
                            b.selection.help = !b.selection.help;
                            cx.notify()
                        })
                        .debug_selector(|| "shortcuts-button".into())
                        .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default()),
                    ),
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
                        let label = planning::item_when(item, day);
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
            .when(self.selection.help, |s| {
                s.child(self.shortcut_help(p, window, cx))
            })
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
            });
        #[cfg(windows_menu)]
        let workspace = self
            .with_windows_title(div().size_full().flex().flex_col(), p, window, cx)
            .child(workspace.flex_1().min_h_0());
        workspace
    }
}
