use super::popover::anchor::{AnchorSource, Hang};
use super::*;

mod columns;
pub(super) use columns::ALIGNED_WIDTH;
mod content;
use content::{RowContent, Waiting, row_content};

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
            .aria_description(self.description(item))
            .when_some(self.task_keys(item), |el, keys| el.aria_keyshortcuts(keys))
            .on_key_down(
                cx.listener(move |b, e: &KeyDownEvent, w, cx| b.task_shortcut(id, e, w, cx)),
            )
    }

    /// Whether Alt+Up and Alt+Down move this task, where it can also be dragged.
    pub(super) fn can_reorder(&self, item: &Item) -> bool {
        matches!(
            self.page,
            Page::Agenda | Page::Inbox | Page::Project(_) | Page::Horizons
        ) && self.reorder_group(item, item)
    }

    /// The keys that work on a task's row or card. Those in a popover take none.
    pub(super) fn task_keys(&self, item: &Item) -> Option<String> {
        if self.editors.panel.is_some() {
            return None;
        }
        let mut keys = vec![];
        if self.can_reorder(item) {
            keys.push("Alt+ArrowUp Alt+ArrowDown");
        }
        keys.extend(["M", "S", "P"]);
        if item
            .project
            .is_some_and(|id| self.planner.project(id).is_some())
        {
            keys.push("C");
        }
        // Only in a list does Space complete the row itself.
        if self.list_page() {
            keys.push("Space");
        }
        Some(keys.join(" "))
    }

    /// What a task's row or card shows besides its title.
    pub(super) fn description(&self, item: &Item) -> String {
        let today = today_date();
        let mut parts = vec![];
        if item.priority {
            parts.push("Priority".to_owned());
        }
        if item.period.is_some() {
            parts.push(format!("Plan: {}", planning::item_when(item, today)));
        } else if item.lane == Horizon::Lifetime {
            parts.push("Plan: Lifetime".into());
        }
        if item.schedule.extra_days == 0 && item.schedule != Schedule::default() {
            parts.push(hours::summary(item.schedule));
        }
        let late = !item.done && item.deadline.is_some_and(|day| day < today);
        if let Some(day) = item.deadline {
            let date = planning::day_label(day, today);
            parts.push(if late {
                format!("Overdue, was due {date}")
            } else if day == today && !item.done {
                "Due today".into()
            } else {
                format!("Due {date}")
            });
        }
        if !late && !item.done && item.overdue(today) {
            parts.push("Overdue".into());
        }
        // A board's own page need not name it on every task.
        let board = item.project.filter(|&id| self.page != Page::Project(id));
        let name = board.map_or("", |id| self.project_name(id));
        if !name.is_empty() {
            parts.push(format!("Board: {name}"));
        }
        let (done, total) = item.progress;
        if total > 0 {
            parts.push(subtask_progress(done, total));
        }
        // Screen readers are not given the key shortcuts, so say how to reorder.
        if self.editors.panel.is_none() && self.can_reorder(item) {
            parts.push("Alt+Up or Alt+Down reorders".into());
        }
        parts.join(". ")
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
                    // Own size: the check mark is drawn to fit its circle.
                    .text_size(px(size * 0.7))
                    .line_height(px(size * 0.7))
                    .child("✓")
            })
    }

    pub(super) fn row(&self, item: &Item, p: Palette, cx: &mut Context<Self>) -> Div {
        self.task_row(item, p, Some(cx), self.list_page())
    }

    /// A row in a lane or a board's List, which focus can move on from. A task
    /// must have only one of these on a page.
    pub(super) fn tracked_row(&self, item: &Item, p: Palette, cx: &mut Context<Self>) -> Div {
        self.task_row(item, p, Some(cx), true)
    }

    pub(super) fn drag_preview_row(&self, item: &Item, p: Palette) -> Div {
        self.task_row(item, p, None, false)
    }

    fn task_row(&self, item: &Item, p: Palette, cx: Option<&Context<Self>>, tracked: bool) -> Div {
        let id = item.id;
        let RowContent {
            waiting,
            deadline,
            schedule,
            period,
            project,
            parent,
            subtasks,
            gutter,
            sortable,
            handle,
            flush_right,
        } = row_content(
            item,
            self.page,
            today_date(),
            item.project.map(|id| self.project_name(id)),
            self.editors.panel.is_some(),
        );
        // A board's List labels the plan, and lines the details up when wide.
        let on_board = matches!(self.page, Page::Project(_));
        let aligned = on_board && self.list_aligned.get();
        let plan = |text: String| {
            if on_board {
                format!("Plan: {text}")
            } else {
                text
            }
        };
        let period = period.map(plan);
        let schedule = schedule.map(|mut line| {
            if item.schedule.extra_days > 0 {
                line.text = plan(line.text);
            }
            line
        });
        let (deadline, schedule, period, subtasks, columns) = if aligned {
            let details = columns::Details {
                deadline,
                schedule,
                period,
                subtasks,
            };
            (None, None, None, None, Some(details))
        } else {
            (deadline, schedule, period, subtasks, None)
        };
        let selected = cx.is_some()
            && matches!(self.editors.inspector.as_ref().or(self.editors.panel.as_ref()), Some(Panel::Inspect(i, _)) if *i == id);
        let layout = cx.map(|_| planning::RowDragLayout::default());
        let controls = layout.as_ref().zip(cx);
        let tracked = cx.filter(|_| tracked);
        let tick_focus = tracked.map(|cx| self.row_handle(id, focus::TICK, cx));
        let task_focus = tracked.map(|cx| self.row_handle(id, focus::TASK, cx));
        let listed = self.list_page();
        let marked = self.selection.ids.contains(&id);
        div()
            .when(cx.is_some(), |s| s.group("task-row"))
            .debug_selector(move || format!("task-row-{id}"))
            .relative()
            .flex()
            .items_start()
            .gap_1()
            .py_1()
            .px_1()
            .when(flush_right, |s| s.pr_0())
            .rounded_md()
            .when(selected, |s| s.bg(p.wash))
            .when_some(controls, |row, (layout, cx)| {
                row.child(Self::measure_drag_row(id, layout, sortable, cx))
            })
            .when(gutter, |row| {
                // Keep the handle inside the gutter, without an extra flex gap.
                row.pl_4().when(handle, |row| {
                    if let Some((layout, cx)) = controls {
                        self.reorder_row(row, id, p, layout, cx)
                    } else {
                        row.child(Self::reorder_grip(p))
                    }
                })
            })
            .child(match cx {
                Some(cx) => self
                    .tick(item, p, cx)
                    .when_some(tick_focus, |s, h| s.track_focus(&h))
                    .into_any_element(),
                None => Self::tick_view(item.done, p).into_any_element(),
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .py(px(3.))
                    .rounded_md()
                    .map(|s| {
                        let Some(Waiting { project, since }) = waiting else {
                            return s.child(ui::task_title(item, p).when(aligned, |s| {
                                s.debug_selector(move || format!("list-title-{id}"))
                                    .flex_1()
                                    .min_w_0()
                            }));
                        };
                        s.child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap_3()
                                .child(div().min_w_0().child(ui::task_title(item, p)))
                                .when_some(project, |s, name| {
                                    s.child(
                                        div()
                                            .text_detail()
                                            .text_color(p.muted)
                                            .truncate()
                                            .child(name.to_string()),
                                    )
                                })
                                .when_some(since, |s, (when, missed)| {
                                    s.child(
                                        div()
                                            .flex_shrink_0()
                                            .text_detail()
                                            .text_color(if missed { p.accent } else { p.muted })
                                            .child(when),
                                    )
                                }),
                        )
                    })
                    .when_some(deadline, |s, line| {
                        s.child(
                            div()
                                .text_detail()
                                .text_color(if line.urgent { p.accent } else { p.muted })
                                .when(line.truncate, |s| s.truncate())
                                .child(line.text),
                        )
                    })
                    .when_some(schedule, |s, line| {
                        s.child(
                            div()
                                .text_detail()
                                .text_color(if line.emphasized { p.accent } else { p.muted })
                                .child(line.text),
                        )
                    })
                    .when_some(period, |s, label| {
                        s.child(div().text_detail().text_color(p.muted).child(label))
                    })
                    .when_some(project, |s, name| {
                        s.child(
                            div()
                                .text_detail()
                                .text_color(p.muted)
                                .truncate()
                                .child(name.to_string()),
                        )
                    })
                    .when_some(parent, |s, parent| {
                        let name = self.item(parent).title.clone();
                        let link = div()
                            .text_detail()
                            .text_color(p.accent)
                            .truncate()
                            .child(format!("↗ {name}"));
                        s.child(match cx {
                            Some(cx) => link
                                .id(("goal", id as u64))
                                .role(Role::Button)
                                .map(|el| ui::keyboard_control(el, p))
                                .aria_label(format!("Open {name}"))
                                .on_click(cx.listener(move |b, e: &ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    b.open(Panel::Inspect(parent, None), e.position(), cx)
                                }))
                                .into_any_element(),
                            None => link.into_any_element(),
                        })
                    })
                    .when_some(subtasks, |s, subtasks| {
                        s.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .mt_1()
                                .text_detail()
                                .text_color(p.muted)
                                .when_some(subtasks.bar, |s, share| {
                                    s.child(
                                        div().w(px(40.)).h(px(4.)).rounded_full().bg(p.line).child(
                                            div()
                                                .h_full()
                                                .rounded_full()
                                                .bg(p.accent)
                                                .w(relative(share)),
                                        ),
                                    )
                                })
                                .child(subtasks.label),
                        )
                    })
                    .when_some(columns, |s, details| {
                        s.flex()
                            .items_start()
                            .gap_3()
                            .children(details.cells(id, p))
                    })
                    .map(|body| {
                        let Some((layout, cx)) = controls else {
                            return body.into_any_element();
                        };
                        self.task_control(body.id(("item", id as u64)), item, p, cx)
                            .when_some(task_focus, |s, h| s.track_focus(&h))
                            .when(listed, |s| s.aria_selected(marked))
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
                                // In a list, Space on a row completes its task.
                                if let ClickEvent::Keyboard(key) = e
                                    && key.button == KeyboardButton::Space
                                    && b.list_page()
                                {
                                    if b.selection.ids.len() < 2 && !b.busy() {
                                        let done = b.item(id).done;
                                        b.write(Change::Complete(id, !done), cx)
                                    }
                                    return;
                                }
                                b.selection.ids.clear();
                                b.open(Panel::Inspect(id, None), e.position(), cx)
                            }))
                            .into_any_element()
                    }),
            )
    }
    /// A Horizons lane's tasks, in the order drawn.
    pub(super) fn lane_items(&self, lane: Horizon) -> Vec<&Item> {
        let place = Placement::new(lane, self.periods[lane as usize]);
        let mut items: Vec<_> = self
            .planner
            .items()
            .iter()
            .filter(|i| place.shows(i))
            .collect();
        if lane == Horizon::Today {
            // Timed tasks follow the clock. The stable sort leaves the rest as dragged.
            items.sort_by_key(|i| (i.schedule.block.is_none(), i.schedule.block));
        }
        items
    }

    /// How many tasks from past periods a lane offers to review.
    pub(super) fn earlier_waiting(&self, lane: Horizon) -> usize {
        let today = today_date();
        let shown = lane.start(self.periods[lane as usize]) == lane.start(today);
        if lane == Horizon::Today || !shown {
            return 0;
        }
        self.planner
            .items()
            .iter()
            .filter(|i| i.lane == lane && !i.done && i.period < lane.start(today))
            .count()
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
        let items = self.lane_items(lane);
        let earlier = self.earlier_waiting(lane);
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
                            .child({
                                let title = calendar::relative_title(lane, date, today_date());
                                let heading = div()
                                    .id(("lane-heading", lane as usize))
                                    .role(Role::Heading)
                                    .aria_label(title)
                                    .flex_1()
                                    .serif()
                                    .text_display()
                                    .when(current_day, |s| s.text_color(p.accent));
                                let page = match lane {
                                    Horizon::Today => Some(Page::Day),
                                    Horizon::Week => Some(Page::Week),
                                    Horizon::Month => Some(Page::Month),
                                    Horizon::Year => Some(Page::Year),
                                    _ => None,
                                };
                                // The heading holds a button, so that it is read as both.
                                match page {
                                    Some(page) => heading.child(
                                        div()
                                            .id(("lane-open", lane as usize))
                                            .role(Role::Button)
                                            .map(|el| ui::keyboard_control(el, p))
                                            .aria_label(format!("{title}, open"))
                                            .cursor_pointer()
                                            .hover(move |s| s.text_color(p.accent))
                                            .child(title)
                                            .on_click(cx.listener(move |this, _, w, cx| {
                                                this.open_planner(page, date, w, cx)
                                            })),
                                    ),
                                    None => heading.child(title),
                                }
                            })
                            .when(current_day, |s| {
                                s.child(
                                    self.action("Expand ↗", p, cx, Self::view_today)
                                        .debug_selector(|| "expand-today".into())
                                        .aria_label("Expand today's tasks")
                                        .tooltip(planning::hint("Expand today's tasks"))
                                        .flex_shrink_0()
                                        .px_1()
                                        .text_detail()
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
                                .text_detail()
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
                            .when(earlier > 0, |s| {
                                s.child(
                                    div()
                                        .id(("earlier", lane as usize))
                                        .role(Role::Button)
                                        .map(|el| ui::keyboard_control(el, p))
                                        .aria_label(format!(
                                            "Review earlier ({earlier}) in {}",
                                            calendar::name(lane)
                                        ))
                                        .text_detail()
                                        .text_color(p.accent)
                                        .cursor_pointer()
                                        .p_2()
                                        .child(format!("Review earlier ({earlier})"))
                                        .anchor_source(
                                            &self.editors.anchors,
                                            ("earlier", lane as usize),
                                            Hang::Control,
                                        )
                                        .on_click(cx.listener(
                                            move |this, e: &ClickEvent, _, cx| {
                                                this.open(Panel::Earlier(lane), e.position(), cx)
                                            },
                                        )),
                                )
                            })
                            .children(
                                items
                                    .into_iter()
                                    // Extend into the scroll area's padding so the handle stays hittable.
                                    .map(|i| self.tracked_row(i, p, cx).ml(px(-12.))),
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
