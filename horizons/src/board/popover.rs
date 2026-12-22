use super::*;

struct ResizeDetails;
impl Render for ResizeDetails {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl Board {
    fn plan_actions(
        &self,
        plan: &editor::Plan,
        label: &'static str,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        ui::footer(p).child(self.cancel_button(p, cx)).child(
            ui::primary("save-plan", label, p)
                .track_focus(&plan.submit)
                .focus(move |s| s.bg(p.ink))
                .on_click(cx.listener(|b, _, _, cx| b.save(cx))),
        )
    }

    fn cancel_button(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        ui::secondary("cancel-panel", "Cancel", p)
            .on_click(cx.listener(|b, _, w, cx| b.cancel_plan(w, cx)))
    }

    pub(super) fn popover(
        &self,
        panel: &Panel,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.render_popover(panel, false, p, window, cx)
    }

    pub(super) fn property_popover(
        &self,
        panel: &Panel,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.render_popover(panel, true, p, window, cx)
    }

    fn render_popover(
        &self,
        panel: &Panel,
        below_property: bool,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let details = matches!(panel, Panel::Inspect(..));
        let max_width = (f32::from(window.viewport_size().width) - 28.).min(780.);
        let width = if details {
            self.details_width.min(max_width)
        } else if matches!(panel, Panel::Search(..) | Panel::UndoHistory(_)) {
            max_width.min(440.)
        } else if matches!(
            panel,
            Panel::Task(_)
                | Panel::When(..)
                | Panel::Field(Field::Deadline(_), _)
                | Panel::BatchSchedule
        ) {
            max_width.min(380.)
        } else {
            max_width.min(320.)
        };
        let underneath = details && self.editors.inspector.is_some();
        // Leave the toolbar and a bottom gutter clear even after snapping a tall menu.
        let top = px(52.);
        let height = workspace_size(window).height;
        let reserve = if matches!(panel, Panel::Browse(_)) {
            // Allow for the toolbar, the board banner or lane tabs, and the lane header.
            if visible_lanes(content_width(window, self.sidebar)) < Horizon::BOARD.len() {
                px(200.)
            } else if height < px(610.) {
                px(236.)
            } else {
                px(272.)
            }
        } else {
            top + px(12.)
        };
        let mut content = div()
            .id(if details { "task-inspector" } else { "popover" })
            .debug_selector(move || {
                if details {
                    "details-panel".into()
                } else {
                    "property-panel".into()
                }
            })
            .max_h((height - reserve).max(px(1.)))
            .overflow_y_scroll()
            .w(px(width))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .when(matches!(panel, Panel::When(..) | Panel::Task(_)), |s| {
                s.gap_2()
            })
            .bg(p.paper)
            .border_1()
            .border_color(p.line)
            .rounded_xl()
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(cx.listener(move |this, event: &MouseDownEvent, w, cx| {
                if this.menu_click(event) {
                    return;
                }
                if details && !underneath {
                    this.close_details(w, cx);
                    return;
                }
                if !underneath
                    && !this.busy()
                    && this.flush_before(cx, |b, _, cx| {
                        b.editors.panel = None;
                        cx.notify()
                    })
                {
                    this.editors.panel = None;
                    cx.notify()
                }
            }));
        match *panel {
            Panel::UndoHistory(count) => {
                content = content.child(self.history_panel(count, p, window, cx));
            }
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
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Choose a day for selected tasks"),
                    )
                    .child(self.picker(None, p, cx))
            }
            Panel::BatchDelete => {
                content = content
                    .child(format!("Move {} tasks to Trash?", self.selection.ids.len()))
                    .child(self.dialog_actions(
                        ui::danger("batch-delete", "Move to Trash", p).on_click(
                            cx.listener(|b, _, _, cx| b.batch(|i| Some(Change::Delete(i.id)), cx)),
                        ),
                        p,
                        cx,
                    ))
            }
            Panel::BatchTag(ref input) => {
                content = content
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Add tags to selected tasks"),
                    )
                    .child(ui::field(input, self.busy(), p))
                    .child(
                        ui::footer(p).child(self.cancel_button(p, cx)).child(
                            ui::primary("apply-tags", "Apply tags", p)
                                .on_click(cx.listener(|b, _, _, cx| b.apply_tags(cx))),
                        ),
                    )
            }
            Panel::RestoreBackup(ref file) => {
                content = content.child(self.confirm_restore(file, p, cx))
            }
            Panel::When(id, ref plan) => {
                content = content
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Schedule"))
                    .child(self.plan_editor(plan, p, cx))
                    .when(
                        plan.lane != Horizon::Today
                            && self.item(id).schedule != Schedule::default(),
                        |s| {
                            s.child(div().text_xs().text_color(p.accent).child(
                                "Applying this change clears any end date, time or repeat rule.",
                            ))
                        },
                    )
                    .when_some(self.error.clone(), |s, e| {
                        s.child(div().text_color(p.accent).text_xs().child(e))
                    })
                    .child(self.plan_actions(plan, "Apply", p, cx));
            }
            Panel::DatePicker => {
                content = content.child(self.picker(Some(self.selected), p, cx));
            }
            Panel::Browse(lane) => {
                content = content.child(self.picker(Some(self.periods[lane as usize]), p, cx));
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
                                    .filter(|i| place.shows(i))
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
                content = content.child(self.detail_fields(editor, item, p, window, cx));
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
                                    .h(px(28.))
                                    .flex()
                                    .items_center()
                                    .px_2()
                                    .text_sm()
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
                    .child(ui::field(&task.title, self.busy(), p))
                    .child(self.task_plan(task, p, cx))
                    .when_some(self.error.clone(), |s, e| {
                        s.child(div().text_color(p.accent).text_xs().child(e))
                    })
                    .child(self.plan_actions(&task.plan, "Save", p, cx));
            }
        }
        if below_property {
            return deferred(
                canvas(
                    move |row, window, cx| {
                        let viewport = window.viewport_size();
                        let top_limit = title_height() + top;
                        let bottom_limit = viewport.height - px(10.);
                        let below = (row.bottom() + px(4.)).max(top_limit);
                        let above = (row.top() - px(4.)).min(bottom_limit);
                        let room_below = bottom_limit - below;
                        let room_above = above - top_limit;
                        // Prefer a scrollable menu below the row, even in a short window.
                        let open_above = room_below < px(72.) && room_above > room_below;
                        let height = if open_above { room_above } else { room_below };
                        let mut content = content.max_h(height.max(px(1.))).into_any_element();
                        let size = content.layout_as_root(
                            size(
                                AvailableSpace::Definite(px(width)),
                                AvailableSpace::MaxContent,
                            ),
                            window,
                            cx,
                        );
                        let left = (row.right() - size.width).clamp(
                            px(10.),
                            (viewport.width - size.width - px(10.)).max(px(10.)),
                        );
                        let top = if open_above {
                            above - size.height
                        } else {
                            below
                        };
                        content.prepaint_at(point(left, top), window, cx);
                        content
                    },
                    |_, mut content, window, cx| content.paint(window, cx),
                )
                .absolute()
                .inset_0(),
            )
            .with_priority(3);
        }
        let mut at = if matches!(panel, Panel::ConfirmMove(..)) {
            point(
                window.viewport_size().width / 2. - px(170.),
                title_height() + workspace_size(window).height / 2. - px(60.),
            )
        } else {
            self.position
        };
        if !details && self.editors.inspector.is_some() {
            // Keep the task visible beside the picker. On compact windows
            // the anchored element clamps to the available viewport.
            at.x =
                window.viewport_size().width - px(self.details_width.min(max_width) + width + 20.);
        } else if at.x + px(width + 20.) > window.viewport_size().width {
            at.x -= px(width + 10.);
        } else {
            at.x += px(10.);
        }
        at.y = (at.y - px(20.)).max(title_height() + top);

        if details {
            // Leave the toolbar and footer accessible even with a long note.
            let top = px(60.);
            let bottom = px(48.);
            at = point(
                window.viewport_size().width - px(width + 10.),
                title_height() + top,
            );
            content = content
                .h((workspace_size(window).height - top - bottom).max(px(1.)))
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
        let anchor = match panel {
            Panel::DatePicker | Panel::Browse(_) => anchored().offset(point(px(0.), px(6.))),
            Panel::Pages => anchored().offset(point(px(0.), px(14.))),
            Panel::Search(None, _) => anchored()
                .anchor(Anchor::TopRight)
                .offset(point(px(0.), px(14.))),
            Panel::UndoHistory(_)
            | Panel::Task(editor::TaskEditor {
                from_toolbar: true, ..
            }) => anchored().anchor(Anchor::TopRight).position(point(
                window.viewport_size().width - px(14.),
                title_height() + top,
            )),
            _ => anchored().position(at),
        };
        deferred(
            anchor
                .snap_to_window_with_margin(Edges {
                    top: title_height() + top,
                    ..Edges::all(px(10.))
                })
                .child(content),
        )
        .with_priority(if details { 1 } else { 3 })
    }
}
