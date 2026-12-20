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
        self.sync_capture(day, window, cx);
        if self.full.is_none()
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
                    .when(sidebar_visible, |s| {
                        s.child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(20.))
                                .child(self.page.title()),
                        )
                    })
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
