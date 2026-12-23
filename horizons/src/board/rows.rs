use super::*;

pub(super) fn subtask_progress(done: usize, total: usize) -> String {
    let noun = if total == 1 { "subtask" } else { "subtasks" };
    format!("{done} of {total} {noun}")
}

impl Board {
    // The grid and full rows use different layouts but the same task controls.
    pub(super) fn task_control(
        &self,
        el: Stateful<Div>,
        item: &Item,
        p: Palette,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = item.id;
        ui::keyboard_control(el, p)
            .role(Role::Button)
            .aria_label(item.title.clone())
            .on_key_down(
                cx.listener(move |b, e: &KeyDownEvent, w, cx| b.task_shortcut(id, e, w, cx)),
            )
    }

    pub(super) fn tick(&self, item: &Item, p: Palette, cx: &Context<Self>) -> Stateful<Div> {
        let view = Self::tick_view(item.done, p);
        self.tick_control(view, item, p, cx)
    }

    /// A tick that fits inside a one-line timeline block.
    pub(super) fn small_tick(&self, item: &Item, p: Palette, cx: &Context<Self>) -> Stateful<Div> {
        let view = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .w(px(16.))
            .rounded_md()
            .debug_selector(|| "hour-tick".into())
            .child(Self::tick_circle(item.done, p, 12.));
        self.tick_control(view, item, p, cx)
    }

    fn tick_control(
        &self,
        view: Div,
        item: &Item,
        p: Palette,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (id, done) = (item.id, item.done);
        view.id(("tick", id as u64))
            .role(Role::CheckBox)
            .map(|el| ui::keyboard_control(el, p))
            .aria_label(item.title.clone())
            .aria_toggled(if done { Toggled::True } else { Toggled::False })
            .cursor_pointer()
            .hover(move |s| s.bg(p.line))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.write(Change::Complete(id, !done), cx)
            }))
    }

    pub(super) fn tick_view(done: bool, p: Palette) -> Div {
        div()
            .p_1()
            .rounded_md()
            .child(Self::tick_circle(done, p, 17.))
    }

    fn tick_circle(done: bool, p: Palette, size: f32) -> Div {
        div()
            .size(px(size))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(if done { p.accent } else { p.muted })
            .when(done, |s| {
                s.bg(p.accent)
                    .text_color(p.paper)
                    .text_size(px(size * 0.7))
                    .line_height(px(size * 0.7))
                    .child("✓")
            })
    }

    pub(super) fn row(&self, item: &Item, p: Palette, cx: &mut Context<Self>) -> Div {
        self.task_row(item, p, Some(cx))
    }

    pub(super) fn drag_preview_row(&self, item: &Item, p: Palette) -> Div {
        self.task_row(item, p, None)
    }

    fn task_row(&self, item: &Item, p: Palette, cx: Option<&Context<Self>>) -> Div {
        let (id, lane) = (item.id, item.lane);
        let (done, total) = item.progress;
        let focus_list = self.page == Page::Inbox;
        // A waiting task reads on one line: title, board, then why it waits.
        let waiting = focus_list && !item.done;
        let count_only = focus_list || matches!(self.page, Page::Project(_));
        let grouped_deadline = self.page == Page::Agenda
            && item.deadline.is_some()
            && item.deadline == agenda::next_date(item);
        let project = item
            .project
            .filter(|_| !matches!(self.page, Page::Project(_)))
            .map(|id| self.project_name(id))
            .filter(|name| !name.is_empty());
        let current = lane.start(today_date());
        let selected = cx.is_some()
            && matches!(self.editors.inspector.as_ref().or(self.editors.panel.as_ref()), Some(Panel::Inspect(i, _)) if *i == id);
        let show_reorder = matches!(
            self.page,
            Page::Agenda | Page::Inbox | Page::Project(_) | Page::Horizons
        );
        let layout = cx.map(|_| planning::RowDragLayout::default());
        let controls = layout.as_ref().zip(cx);
        div()
            .when(cx.is_some(), |s| s.group("task-row"))
            .debug_selector(move || format!("task-row-{id}"))
            .relative()
            .flex()
            .items_start()
            .gap_1()
            .py_1()
            .px_1()
            .when(self.page == Page::Horizons, |s| s.pr_0())
            .rounded_md()
            .when(selected, |s| s.bg(p.wash))
            .when_some(controls, |row, (layout, cx)| {
                row.child(Self::measure_drag_row(
                    id,
                    layout,
                    show_reorder && !item.done,
                    cx,
                ))
            })
            .when(show_reorder, |row| {
                // Keep the handle inside the gutter, without an extra flex gap.
                let sorted = (self.page == Page::Inbox && item.overdue(today_date()))
                    || (self.page == Page::Horizons && item.schedule.block.is_some());
                row.pl_4().when(!item.done && !sorted, |row| {
                    if let Some((layout, cx)) = controls {
                        self.reorder_row(row, id, p, layout, cx)
                    } else {
                        row.child(Self::reorder_grip(p))
                    }
                })
            })
            .child(match cx {
                Some(cx) => self.tick(item, p, cx).into_any_element(),
                None => Self::tick_view(item.done, p).into_any_element(),
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .py(px(3.))
                    .rounded_md()
                    .map(|s| {
                        if !waiting {
                            return s.child(ui::task_title(item, p));
                        }
                        let (when, missed) = backlog::waiting_since(item, today_date());
                        s.child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap_3()
                                .child(div().min_w_0().child(ui::task_title(item, p)))
                                .when_some(project, |s, name| {
                                    s.child(
                                        div()
                                            .text_xs()
                                            .text_color(p.muted)
                                            .truncate()
                                            .child(name.to_string()),
                                    )
                                })
                                .when(!when.is_empty(), |s| {
                                    s.child(
                                        div()
                                            .flex_shrink_0()
                                            .text_xs()
                                            .text_color(if missed { p.accent } else { p.muted })
                                            .child(when),
                                    )
                                }),
                        )
                    })
                    .when_some(item.deadline.filter(|_| !waiting), |s, day| {
                        s.child(
                            div()
                                .text_xs()
                                .text_color(if day <= today_date() {
                                    p.accent
                                } else {
                                    p.muted
                                })
                                .when(grouped_deadline, |s| s.truncate())
                                .child(if grouped_deadline {
                                    project.map_or_else(
                                        || "Deadline".to_string(),
                                        |name| format!("Deadline  ·  {name}"),
                                    )
                                } else {
                                    format!("Due: {}", planning::day_label(day, today_date()))
                                }),
                        )
                    })
                    .when(!waiting && item.schedule != Schedule::default(), |s| {
                        s.child(
                            div()
                                .text_xs()
                                .text_color(
                                    if matches!(
                                        self.page,
                                        Page::Week | Page::Horizons | Page::CalendarGrid
                                    ) {
                                        p.muted
                                    } else {
                                        p.accent
                                    },
                                )
                                .child(if item.schedule.extra_days > 0 {
                                    planning::item_when(item, today_date())
                                } else {
                                    hours::summary(item.schedule)
                                }),
                        )
                    })
                    .when(
                        !waiting
                            && item.schedule.extra_days == 0
                            && !(self.page == Page::CalendarGrid && self.editors.panel.is_none())
                            && ((self.page != Page::Horizons
                                && !self.page.is_planner()
                                && item.period != current
                                && !(self.page == Page::Agenda
                                    && item.lane == Horizon::Today
                                    && item
                                        .deadline
                                        .is_none_or(|deadline| item.period <= Some(deadline))))
                                || (matches!(self.page, Page::Project(_))
                                    && item.period.is_some())),
                        |s| {
                            let label = planning::when_label(item.lane, item.period, today_date());
                            s.child(div().text_xs().text_color(p.muted).child(label))
                        },
                    )
                    .when_some(
                        project.filter(|_| !grouped_deadline && !waiting),
                        |s, name| {
                            s.child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted)
                                    .truncate()
                                    .child(name.to_string()),
                            )
                        },
                    )
                    .when_some(
                        item.parent.filter(|_| focus_list && !waiting),
                        |s, parent| {
                            let link = div()
                                .text_xs()
                                .text_color(p.accent)
                                .truncate()
                                .child(format!("↗ {}", self.item(parent).title));
                            s.child(match cx {
                                Some(cx) => link
                                    .id(("goal", id as u64))
                                    .on_click(cx.listener(move |b, e: &ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        b.open(Panel::Inspect(parent, None), e.position(), cx)
                                    }))
                                    .into_any_element(),
                                None => link.into_any_element(),
                            })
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
                                .when(
                                    !count_only
                                        && !matches!(
                                            (self.page, lane),
                                            (Page::Horizons, _)
                                                | (Page::Week, Horizon::Week)
                                                | (Page::Month, Horizon::Month | Horizon::Week)
                                                | (Page::Year, Horizon::Year | Horizon::Month)
                                        ),
                                    |s| {
                                        s.child(
                                            div()
                                                .w(px(40.))
                                                .h(px(4.))
                                                .rounded_full()
                                                .bg(p.line)
                                                .child(
                                                    div()
                                                        .h_full()
                                                        .rounded_full()
                                                        .bg(p.accent)
                                                        .w(relative(done as f32 / total as f32)),
                                                ),
                                        )
                                    },
                                )
                                .child(if count_only {
                                    subtask_progress(done, total)
                                } else {
                                    format!("{done} of {total}")
                                }),
                        )
                    })
                    .map(|body| {
                        let Some((layout, cx)) = controls else {
                            return body.into_any_element();
                        };
                        self.task_control(body.id(("item", id as u64)), item, p, cx)
                            .cursor_pointer()
                            .hover(move |s| s.text_color(p.accent))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |b, e: &MouseDownEvent, _, cx| {
                                    b.open(Panel::Menu(id), e.position, cx)
                                }),
                            )
                            .when(self.editors.panel.is_none(), |s| {
                                self.task_row_drag(s, item, p, layout, cx)
                            })
                            .on_click(cx.listener(move |b, e: &ClickEvent, w, cx| {
                                let mods = e.modifiers();
                                if (mods.platform || mods.control || mods.shift)
                                    && b.select_row(id, mods.shift, w, cx)
                                {
                                    return;
                                }
                                b.selection.ids.clear();
                                b.open(Panel::Inspect(id, None), e.position(), cx)
                            }))
                            .into_any_element()
                    }),
            )
    }
    pub(super) fn lane(
        &self,
        lane: Horizon,
        count: usize,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let today = lane == Horizon::Today;
        let date = self.periods[lane as usize];
        let place = Placement::new(lane, date);
        let supports_note = matches!(lane, Horizon::Week | Horizon::Month);
        let align_notes = [Horizon::Week, Horizon::Month]
            .into_iter()
            .any(|unit| self.has_note(Placement::new(unit, self.periods[unit as usize])));
        let current_day = today && date == today_date();
        let mut items: Vec<_> = self.items.iter().filter(|i| place.shows(i)).collect();
        if today {
            // Timed tasks follow the clock. The stable sort leaves the rest as dragged.
            items.sort_by_key(|i| (i.schedule.block.is_none(), i.schedule.block));
        }
        let earlier = self
            .items
            .iter()
            .filter(|i| i.lane == lane && !i.done && i.period < lane.start(today_date()))
            .count();
        // Overdue tasks leave Today overnight, so say when some are waiting.
        let backlog = current_day
            .then(|| self.backlog())
            .and_then(|(late, undated)| match (late.len(), undated.len()) {
                (0, 0) => None,
                (0, undated) => Some(format!("Choose from Backlog ({undated})")),
                (late, _) => Some(format!("{late} overdue in Backlog")),
            });
        let scroll = self.selection.lanes[lane as usize].clone();
        div()
            .id(("email-lane", lane as usize))
            .role(Role::List)
            .aria_label(calendar::name(lane))
            .email_drop(Destination::At(place), p, cx)
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(relative(1. / count as f32))
            .h_full()
            .pr_3()
            .pt_3()
            .border_r_1()
            .border_color(p.wash)
            .child(
                div()
                    .group("period-header")
                    .debug_selector(|| format!("lane-header-{}", calendar::name(lane)))
                    .relative()
                    .ml_5()
                    .mr_2()
                    .pb_3()
                    .mb_2()
                    .border_b_1()
                    .border_color(p.line)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .id(("lane-heading", lane as usize))
                                    .role(Role::Heading)
                                    .aria_label(calendar::relative_title(lane, date, today_date()))
                                    .flex_1()
                                    .when(
                                        matches!(
                                            lane,
                                            Horizon::Today
                                                | Horizon::Week
                                                | Horizon::Month
                                                | Horizon::Year
                                        ),
                                        |s| {
                                            ui::keyboard_control(s, p)
                                                .cursor_pointer()
                                                .hover(move |s| s.text_color(p.accent))
                                                .on_click(cx.listener(move |this, _, w, cx| {
                                                    let page = match lane {
                                                        Horizon::Today => Page::Day,
                                                        Horizon::Year => Page::Year,
                                                        Horizon::Month => Page::Month,
                                                        _ => Page::Week,
                                                    };
                                                    this.open_planner(page, date, w, cx)
                                                }))
                                        },
                                    )
                                    .font_family("Georgia")
                                    .text_size(px(26.))
                                    .line_height(px(34.))
                                    .when(current_day, |s| s.text_color(p.accent))
                                    .child(calendar::relative_title(lane, date, today_date())),
                            )
                            .when(current_day, |s| {
                                s.child(
                                    self.action("Expand ↗", p, cx, Self::view_today)
                                        .debug_selector(|| "expand-today".into())
                                        .aria_label("Expand today's tasks")
                                        .tooltip(planning::hint("Expand today's tasks"))
                                        .flex_shrink_0()
                                        .px_1()
                                        .text_xs()
                                        .text_color(p.muted),
                                )
                            })
                            .when(supports_note, |s| s.child(self.note_pencil(place, p, cx))),
                    )
                    .when(lane != Horizon::Lifetime, |s| {
                        s.child(self.period_controls(lane, p, cx))
                    })
                    .when(lane == Horizon::Lifetime, |s| {
                        s.child(
                            div()
                                .h(px(28.))
                                .flex()
                                .items_center()
                                .text_xs()
                                .text_color(p.muted)
                                .child("Anytime"),
                        )
                    })
                    .when(align_notes, |s| {
                        s.child(if supports_note {
                            self.note_line(place, p, cx).h(px(20.))
                        } else {
                            div().h(px(20.))
                        })
                    })
                    .map(|s| {
                        if let Some(panel @ Panel::Browse(active)) = &self.editors.panel
                            && *active == lane
                        {
                            s.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top(relative(1.))
                                    .child(self.popover(panel, p, w, cx)),
                            )
                        } else {
                            s
                        }
                    }),
            )
            .child(
                div()
                    .id(("items", lane as usize))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .pb_2()
                    .drag_over::<calendar::Dragged>(move |s, _, _, _| s.bg(p.wash))
                    .on_drop(cx.listener(move |this, d: &calendar::Dragged, _, cx| {
                        this.move_task(d.0, place, cx)
                    }))
                    .child(
                        // Shrinks to make room for the footer, never the reverse.
                        div()
                            .id(("list", lane as usize))
                            .debug_selector(move || format!("lane-list-{}", calendar::name(lane)))
                            .pl_3()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&scroll)
                            .when(
                                !today
                                    && earlier > 0
                                    && lane.start(date) == lane.start(today_date()),
                                |s| {
                                    s.child(
                                        div()
                                            .id(("earlier", lane as usize))
                                            .text_xs()
                                            .text_color(p.accent)
                                            .cursor_pointer()
                                            .p_2()
                                            .child(format!("Review earlier ({earlier})"))
                                            .on_click(cx.listener(
                                                move |this, e: &ClickEvent, _, cx| {
                                                    this.open(
                                                        Panel::Earlier(lane),
                                                        e.position(),
                                                        cx,
                                                    )
                                                },
                                            )),
                                    )
                                },
                            )
                            .children(
                                items
                                    .into_iter()
                                    // Extend into the scroll area's padding so the handle stays hittable.
                                    .map(|i| self.row(i, p, cx).ml(px(-12.))),
                            ),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_shrink_0()
                            .pl_3()
                            .child(
                                // A rule only while part of the list is out of sight.
                                canvas(
                                    |_, _, _| (),
                                    move |bounds, _, window, _| {
                                        if scroll.max_offset().y > px(0.) {
                                            window.paint_quad(fill(bounds, p.line));
                                        }
                                    },
                                )
                                .absolute()
                                .top_0()
                                .left_5()
                                .right_2()
                                .h(px(1.)),
                            )
                            .child(self.inline_add(place, lane as usize, p, cx))
                            .when_some(backlog, |s, label| {
                                s.child(
                                    div()
                                        .flex()
                                        .child(self.choose_link(date, label, None, p, cx)),
                                )
                            }),
                    ),
            )
    }
}
