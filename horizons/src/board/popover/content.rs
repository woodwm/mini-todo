use super::*;

impl Board {
    pub(super) fn popover_content(
        &self,
        content: Stateful<Div>,
        panel: &Panel,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        match *panel {
            Panel::UndoHistory(count) => content.child(self.history_panel(count, p, window, cx)),
            Panel::MoveCard(..)
            | Panel::ColumnMenu(..)
            | Panel::Field(..)
            | Panel::RemoveColumn(..)
            | Panel::BoardMenu(_)
            | Panel::Menu(_)
            | Panel::InspectMenu(..)
            | Panel::Search(..)
            | Panel::Boards(_)
            | Panel::ConfirmDelete(_)
            | Panel::ConfirmBoard(_)
            | Panel::ConfirmMove(_, _)
            | Panel::Pages => content.child(self.actions_panel(panel, p, cx)),
            Panel::BatchSchedule => content
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Choose a day for selected tasks"),
                )
                .child(self.picker(None, p, cx)),
            Panel::BatchDelete => self.batch_delete_form(content, p, cx),
            Panel::BatchTag(ref input) => self.batch_tag_form(content, input, p, cx),
            Panel::RestoreBackup(ref file) => content.child(self.confirm_restore(file, p, cx)),
            Panel::When(id, ref plan) => {
                let outside = self.when_row_outside(window);
                self.when_form(content, id, plan, outside, p, cx)
            }
            Panel::DatePicker => content.child(self.picker(Some(self.selected), p, cx)),
            Panel::Browse(lane) => {
                content.child(self.picker(Some(self.periods[lane as usize]), p, cx))
            }
            Panel::GoToDate => content.child(self.picker(self.shown_date(), p, cx)),
            Panel::Choose(ref list) => content.child(self.choose_list(list, p, cx)),
            Panel::Earlier(lane) => self.earlier_list(content, lane, p, cx),
            Panel::List(place) => self.place_list(content, place, p, cx),
            Panel::NewBoard(..) => unreachable!("board chooser renders separately"),
            Panel::Inspect(_, None) => unreachable!("details are prepared before rendering"),
            Panel::Inspect(id, Some(ref editor)) => {
                self.inspect_content(content, id, editor, p, window, cx)
            }
            Panel::Task(ref task) => self.task_form(content, task, p, cx),
        }
    }

    fn batch_delete_form(
        &self,
        content: Stateful<Div>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        content
            .child(ui::readable(
                div(),
                "confirm-title",
                format!("Move {} tasks to Trash?", self.selection.ids.len()),
            ))
            .child(self.dialog_actions(
                ui::danger("batch-delete", "Move to Trash", p).on_click(
                    cx.listener(|b, _, _, cx| b.batch(|i| Some(Change::Delete(i.id)), cx)),
                ),
                p,
                cx,
            ))
    }

    fn batch_tag_form(
        &self,
        content: Stateful<Div>,
        input: &Entity<InputState>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        content
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Add tags to selected tasks"),
            )
            .child(ui::named_field(input, "Tags", self.busy(), p))
            .child(
                ui::footer(p).child(self.cancel_button(p, cx)).child(
                    ui::primary("apply-tags", "Apply tags", p)
                        .on_click(cx.listener(|b, _, _, cx| b.apply_tags(cx))),
                ),
            )
    }

    fn when_form(
        &self,
        content: Stateful<Div>,
        id: i64,
        plan: &editor::Plan,
        row_outside: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        content
            .when(!row_outside, |s| {
                s.child(div().font_weight(FontWeight::SEMIBOLD).child("Schedule"))
            })
            .child(self.plan_editor(plan, row_outside, p, cx))
            .when(
                plan.lane != Horizon::Today && self.item(id).schedule != Schedule::default(),
                |s| {
                    s.child(
                        div().text_detail().text_color(p.accent).child(
                            "Applying this change clears any end date, time or repeat rule.",
                        ),
                    )
                },
            )
            .when_some(self.error.clone(), |s, e| {
                s.child(div().text_color(p.accent).text_detail().child(e))
            })
            .child(self.plan_actions(plan, "Apply", p, cx))
    }

    // The date that "Go to date" starts from on the current page.
    fn shown_date(&self) -> Option<NaiveDate> {
        match self.page {
            Page::Horizons => Some(self.periods[Horizon::Today as usize]),
            Page::Day | Page::Week | Page::Month | Page::Year | Page::CalendarGrid => {
                Some(self.selected)
            }
            _ => None,
        }
    }

    fn earlier_list(
        &self,
        content: Stateful<Div>,
        lane: Horizon,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        content.child("Earlier unfinished items").child(
            div()
                .id("earlier-list")
                .max_h(px(260.))
                .overflow_y_scroll()
                .children(
                    self.planner
                        .items()
                        .iter()
                        .filter(|i| {
                            i.lane == lane && !i.done && i.period < lane.start(today_date())
                        })
                        .map(|i| self.row(i, p, cx)),
                ),
        )
    }

    fn place_list(
        &self,
        content: Stateful<Div>,
        place: Placement,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        content
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(place.lane.subtitle(place.date)),
            )
            .child(
                div()
                    .id("all-items")
                    .max_h(px(240.))
                    .overflow_y_scroll()
                    .children(
                        self.planner
                            .items()
                            .iter()
                            .filter(|i| place.shows(i))
                            .map(|i| self.row(i, p, cx)),
                    ),
            )
            .child(
                div()
                    .id("add-here")
                    .role(Role::Button)
                    .aria_label(format!("Add item to {}", place.lane.subtitle(place.date)))
                    .map(|s| ui::keyboard_control(s, p))
                    .cursor_pointer()
                    .text_color(p.accent)
                    .child("＋ Add item")
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.add_at(place, this.position, w, cx)),
                    ),
            )
    }

    // The docked details panel: a scrolling body over the task's actions.
    fn inspect_content(
        &self,
        content: Stateful<Div>,
        id: i64,
        editor: &details::Editor,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let item = self.item(id);
        let mut body = div()
            .id("details-body")
            .debug_selector(|| "details-body".into())
            .min_h_0()
            .flex_1()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .overflow_y_scroll()
            .track_scroll(&editor.compact_scroll);
        if let Some(parent) = item.parent {
            let parent = self.item(parent);
            let pid = parent.id;
            body = body.child(
                div()
                    .id("parent")
                    .role(Role::Button)
                    .aria_label(format!("Open parent task {}", parent.title))
                    .map(|s| ui::keyboard_control(s, p))
                    .cursor_pointer()
                    .text_color(p.muted)
                    .text_detail()
                    .child(format!("↳ {}", parent.title))
                    .on_click(
                        cx.listener(move |b, _, w, cx| b.open_related_task(pid, b.position, w, cx)),
                    ),
            );
        }
        body = body.child(self.detail_fields(editor, item, p, window, cx));
        body = body.when(item.progress.1 > 0, |s| {
            s.child(self.inspect_children(id, p, cx))
        });
        content
            .child(body)
            .child(self.compact_task_actions(item, editor, p, cx))
    }

    fn inspect_children(&self, id: i64, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("children")
            .debug_selector(|| "details-subtasks".into())
            .flex_shrink_0()
            .max_h(px(150.))
            .overflow_y_scroll()
            .children(
                self.planner
                    .items()
                    .iter()
                    .filter(|i| i.parent == Some(id))
                    .map(|i| {
                        let child = i.id;
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .py_1()
                            .child(self.tick(i, p, cx))
                            .child(
                                div()
                                    .id(("inspect-child", child as u64))
                                    .debug_selector(move || format!("inspect-child-{child}"))
                                    .role(Role::Button)
                                    .aria_label(format!("Open subtask {}", i.title))
                                    .map(|s| ui::keyboard_control(s, p))
                                    .cursor_pointer()
                                    .hover(move |s| s.text_color(p.accent))
                                    .on_click(cx.listener(move |b, _, w, cx| {
                                        b.open_related_task(child, b.position, w, cx)
                                    }))
                                    .flex_1()
                                    .min_w_0()
                                    .when(i.done, |s| s.line_through().text_color(p.muted))
                                    .child(i.title.clone()),
                            )
                            .child(
                                div()
                                    .text_detail()
                                    .text_color(p.muted)
                                    .child(i.lane.subtitle(i.period.unwrap_or_else(today_date))),
                            )
                    }),
            )
    }

    fn task_form(
        &self,
        content: Stateful<Div>,
        task: &TaskEditor,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let title = task
            .parent
            .map(|id| details::child_label(self.item(id).lane))
            .unwrap_or("New task");
        content
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(ui::named_field(&task.title, "Task title", self.busy(), p))
            .child(self.task_plan(task, p, cx))
            .when_some(self.choose_instead(task, cx), |s, date| {
                // Sharing the form's position keeps the list where it was.
                let link = self.choose_link(
                    date,
                    "Choose from Backlog".into(),
                    Some(self.position),
                    p,
                    cx,
                );
                s.child(div().flex().child(link.track_focus(&task.plan.choose)))
            })
            .when_some(self.error.clone(), |s, e| {
                s.child(div().text_color(p.accent).text_detail().child(e))
            })
            .child(self.plan_actions(&task.plan, "Save", p, cx))
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn panel_controls_have_roles_and_names() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
    let create = |title: &str, parent: Option<i64>| {
        db.commit(Change::Create {
            title: title.into(),
            place: Placement::new(Horizon::Today, today),
            parent,
            schedule: Schedule::default(),
            project: None,
        })
        .unwrap()
        .created
        .unwrap()
    };
    let parent = create("Conference", None);
    let child = create("Book flights", Some(parent));
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), db.load().unwrap(), vec![], false, w, cx);
        b.guide = false;
        b
    });
    cx.simulate_resize(size(px(1400.), px(900.)));
    cx.simulate_accessibility_activation();
    let at = point(px(100.), px(100.));
    let nodes = |cx: &mut VisualTestContext| {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|w, cx| w.draw(cx).clear(cx));
        }
        let json = cx.update(|w, _| w.debug_a11y_tree_json().unwrap());
        let tree: serde_json::Value = serde_json::from_str(&json).unwrap();
        tree["nodes"]
            .as_object()
            .unwrap()
            .values()
            .map(|node| node["aria"].clone())
            .collect::<Vec<_>>()
    };
    let has = |nodes: &[serde_json::Value], role: &str, label: &str| {
        assert!(
            nodes
                .iter()
                .any(|n| n["role"] == role && n["label"] == label),
            "no {role} named {label}"
        );
    };
    let named = |nodes: &[serde_json::Value], label: &str| {
        assert!(
            nodes.iter().any(|n| n["label"] == label),
            "nothing named {label}"
        );
    };

    board.update(cx, |b, cx| b.open(Panel::Inspect(parent, None), at, cx));
    let tree = nodes(cx);
    has(&tree, "Button", "Open subtask Book flights");
    named(&tree, "Deadline");

    board.update(cx, |b, cx| b.open(Panel::Inspect(child, None), at, cx));
    let tree = nodes(cx);
    has(&tree, "Button", "Open parent task Conference");

    cx.update(|w, cx| board.update(cx, |b, cx| b.open_when(child, at, w, cx)));
    let tree = nodes(cx);
    has(&tree, "RadioButton", "Day");
    has(&tree, "Button", "Previous month");
    has(&tree, "Button", "Next month");
    has(&tree, "Button", &today.to_string());
    named(&tree, "Date");

    cx.update(|w, cx| board.update(cx, |b, cx| b.search(None, at, w, cx)));
    let tree = nodes(cx);
    has(&tree, "CheckBox", "Done tasks");
    has(&tree, "CheckBox", "Starred tasks");
    named(&tree, "Search tasks");
}
