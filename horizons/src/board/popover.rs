use super::*;

struct ResizeDetails;
impl Render for ResizeDetails {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl Board {
    pub(super) fn popover(
        &self,
        panel: &Panel,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let details = matches!(panel, Panel::Inspect(..));
        let max_width = (f32::from(window.viewport_size().width) - 28.).min(780.);
        let width = if details {
            self.details_width.min(max_width)
        } else if matches!(panel, Panel::Search(..)) {
            max_width.min(440.)
        } else if matches!(panel, Panel::Task(_) | Panel::When(..)) {
            max_width.min(380.)
        } else {
            320.
        };
        let underneath = details && self.inspector.is_some();
        let mut content = div()
            .id(if details { "task-inspector" } else { "popover" })
            .max_h(window.viewport_size().height - px(24.))
            .overflow_y_scroll()
            .w(px(width))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .bg(p.paper)
            .border_1()
            .border_color(p.line)
            .rounded_xl()
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                if !underneath && !this.busy && this.flush_document(cx) {
                    this.panel = None;
                    cx.notify()
                }
            }));
        match *panel {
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
                    .child("Choose a day for selected tasks")
                    .child(self.picker(None, p, cx))
            }
            Panel::BatchDelete => {
                content = content
                    .child(format!("Move {} tasks to Trash?", self.selection.ids.len()))
                    .child(
                        self.action("Move to Trash", p, cx, |b, _, cx| {
                            b.batch(|i| Some(Change::Delete(i.id)), cx)
                        })
                        .text_color(p.accent),
                    )
                    .child(self.action("Cancel", p, cx, |b, _, cx| {
                        b.panel = None;
                        cx.notify()
                    }))
            }
            Panel::BatchTag(ref input) => {
                content = content
                    .child("Add tags to selected tasks")
                    .child(Input::new(input))
                    .child(self.action("Apply tags", p, cx, |b, _, cx| b.apply_tags(cx)))
            }
            Panel::RestoreBackup(ref file) => {
                content = content.child(self.confirm_restore(file, p, cx))
            }
            Panel::When(id, ref plan) => {
                content = content
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("When"))
                    .child(self.plan_editor(plan, p, cx))
                    .when(
                        plan.lane != Horizon::Today
                            && self.item(id).schedule != Schedule::default(),
                        |s| {
                            s.child(
                                div().text_xs().text_color(p.accent).child(
                                    "Applying this change removes the time and repeat rule.",
                                ),
                            )
                        },
                    )
                    .when_some(self.error.clone(), |s, e| {
                        s.child(div().text_color(p.accent).text_xs().child(e))
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .items_center()
                            .gap_2()
                            .child(self.action("Cancel", p, cx, |b, w, cx| b.cancel_plan(w, cx)))
                            .child(
                                div()
                                    .id("apply-plan")
                                    .rounded_md()
                                    .cursor_pointer()
                                    .px_4()
                                    .py_1()
                                    .bg(p.ink)
                                    .text_color(p.paper)
                                    .hover(move |s| s.bg(p.accent))
                                    .child("Apply")
                                    .on_click(cx.listener(|b, _, _, cx| b.save(cx))),
                            ),
                    );
            }
            Panel::Browse(lane) => {
                content = content
                    .child(format!("Show {}", calendar::name(lane).to_lowercase()))
                    .child(self.picker(Some(self.periods[lane as usize]), p, cx));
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
                                    .filter(|i| place.matches(i))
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
                content = content.child(self.detail_fields(editor, item, p, cx));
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
                                    .p_2()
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
                    .child(Input::new(&task.title).disabled(self.busy))
                    .child(self.task_plan(task, p, cx))
                    .when_some(self.error.clone(), |s, e| {
                        s.child(div().text_color(p.accent).text_xs().child(e))
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                div()
                                    .id("cancel")
                                    .cursor_pointer()
                                    .p_2()
                                    .child("Cancel")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if !this.busy {
                                            this.panel = None;
                                            cx.notify()
                                        }
                                    })),
                            )
                            .child(
                                div()
                                    .id("save")
                                    .cursor_pointer()
                                    .px_4()
                                    .py_2()
                                    .rounded_md()
                                    .bg(p.ink)
                                    .text_color(p.paper)
                                    .child("Save")
                                    .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                            ),
                    );
            }
        }
        let mut at = if matches!(panel, Panel::ConfirmMove(..)) {
            point(
                window.viewport_size().width / 2. - px(170.),
                window.viewport_size().height / 2. - px(60.),
            )
        } else {
            self.position
        };
        if !details && self.inspector.is_some() {
            // Keep the task visible beside the picker. On compact windows
            // the anchored element clamps to the available viewport.
            at.x =
                window.viewport_size().width - px(self.details_width.min(max_width) + width + 20.);
        } else if at.x + px(width + 20.) > window.viewport_size().width {
            at.x -= px(width + 10.);
        } else {
            at.x += px(10.);
        }
        at.y -= px(20.);

        if details {
            at = point(window.viewport_size().width - px(width + 10.), px(10.));
            content = content
                .h(window.viewport_size().height - px(20.))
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
        deferred(
            anchored()
                .position(at)
                .snap_to_window_with_margin(px(10.))
                .child(content),
        )
        .with_priority(if details { 1 } else { 3 })
    }
}
