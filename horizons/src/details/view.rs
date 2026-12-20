use super::*;
use bearing_core::service::{TaskId, children};

const FLAG_ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 21V4c5-4 9 4 15 0v10c-6 4-10-4-15 0"/></svg>"#;

impl Board {
    fn notes_view(
        &self,
        id: i64,
        d: &Editor,
        full: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let toolbar = div()
            .flex()
            .items_center()
            .gap_1()
            .text_sm()
            .when(full && d.editing, |s| {
                s.children(
                    [
                        ("B", "**", "**", "bold"),
                        ("I", "*", "*", "italic"),
                        ("H2", "## ", "", "Heading"),
                        ("• List", "- ", "", "Item"),
                        ("☐", "- [ ] ", "", "Task"),
                        ("Quote", "> ", "", "Quote"),
                        ("Link", "[", "](https://)", "Link text"),
                        ("Code", "`", "`", "code"),
                    ]
                    .map(|(label, prefix, suffix, hint)| {
                        self.action(label, p, cx, move |b, w, cx| {
                            b.format_notes(prefix, suffix, hint, w, cx)
                        })
                        .px(px(5.))
                        .when(label == "B", |s| s.font_weight(FontWeight::BOLD))
                        .when(label == "I", |s| s.italic())
                    }),
                )
            })
            .when(!d.editing || !full, |s| {
                s.child(
                    div()
                        .text_xs()
                        .text_color(p.muted)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Notes"),
                )
            })
            .child(div().flex_1())
            .child(
                ui::secondary(
                    "toggle-notes",
                    if full {
                        if d.editing { "Done" } else { "Edit" }
                    } else if d.editing {
                        "Preview"
                    } else {
                        "Edit Markdown"
                    },
                    p,
                )
                .text_xs()
                .on_click(cx.listener(|b, _, w, cx| b.toggle_source(w, cx)))
                .text_color(p.accent),
            );
        let mut container = div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap_2()
            .child(toolbar)
            .flex_1()
            .when(full, |s| s.min_h_0())
            .when(!full, |s| s.min_h(px(172.)));
        if full && let Some(live) = &d.live {
            container = container
                .capture_action(cx.listener(|b, _: &gpui_kit::base::input::Undo, w, cx| {
                    b.live_history(false, w, cx)
                }))
                .capture_action(cx.listener(|b, _: &gpui_kit::base::input::Redo, w, cx| {
                    b.live_history(true, w, cx)
                }))
                .on_mouse_down_out(cx.listener(|b, event: &MouseDownEvent, w, cx| {
                    if b.menu_click(event) {
                        return;
                    }
                    if let Some((_, d)) = &mut b.editors.full
                        && d.editing
                    {
                        d.read_document(w, cx);
                        if d.live
                            .as_ref()
                            .is_some_and(|live| live.field.read(cx).focus_handle(cx).is_focused(w))
                        {
                            b.focus.focus(w, cx);
                        }
                        cx.notify();
                    }
                }))
                .child(
                    document_field("document-notes", d.editing, p)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|b, e: &MouseDownEvent, _, cx| {
                                if let Some((_, d)) = &mut b.editors.full
                                    && let Some(live) = &mut d.live
                                {
                                    live.pending_link =
                                        if !d.editing && e.click_count == 1 && !e.modifiers.shift {
                                            live.link_at_cursor(cx)
                                        } else {
                                            None
                                        };
                                }
                            }),
                        )
                        .on_click(cx.listener(|b, _, w, cx| {
                            if let Some((_, d)) = &mut b.editors.full
                                && let Some(live) = &mut d.live
                                && let Some(url) = live.pending_link.take()
                                && live.field.read(cx).selected_range().is_empty()
                            {
                                d.read_document(w, cx);
                                b.focus.focus(w, cx);
                                confirm_link(&url, w, cx);
                                cx.notify();
                            }
                        }))
                        .flex_1()
                        .min_h_0()
                        .pl(px(1.))
                        .child(
                            gpui_kit::component::input::Editor::new(&live.field)
                                .disabled(self.busy())
                                .bordered(false)
                                .appearance(false)
                                .font_family(".SystemUIFont")
                                .h(relative(1.))
                                .text_size(px(16.))
                                .line_height(px(26.)),
                        ),
                );
        } else if d.editing {
            container = container.child(
                div().flex_1().min_h_0().child(
                    Textarea::new(&d.notes)
                        .disabled(self.busy())
                        .h(relative(1.)),
                ),
            );
        } else {
            let view =
                mini_todo_markdown::view(("notes-preview", id as u64), d.notes.read(cx).value())
                    .style(
                        gpui_kit::base::TextViewStyle::default()
                            .with_foreground(p.ink.into())
                            .with_link(p.accent.into())
                            .with_muted_foreground(p.muted.into())
                            .with_border(p.line.into())
                            .with_code_background(p.wash.into()),
                    )
                    .image_source(|_| ImageSource::Custom(Arc::new(|_, _| None)))
                    .on_link_click(|url, evt, w, cx| {
                        cx.stop_propagation();
                        if evt.standard_click() {
                            confirm_link(url, w, cx);
                        }
                    });
            container = container.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .border_1()
                    .border_color(p.line)
                    .rounded_md()
                    .child(
                        div()
                            .id(("notes-scroll", id as u64))
                            .size_full()
                            .p_2()
                            .child(view)
                            .overflow_y_scrollbar(),
                    ),
            );
        }
        container
    }

    fn task_properties(&self, item: &Item, p: Palette, cx: &mut Context<Self>) -> Div {
        let id = item.id;
        let when = planning::item_when(item, today_date());
        let deadline = item
            .deadline
            .map(|day| planning::day_label(day, today_date()))
            .unwrap_or_else(|| "Add deadline".into());
        let has_boards = self
            .projects
            .iter()
            .any(|board| !board.archived && board.template.is_none());
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_1()
            .child(
                ui::row("when", "When", when, icon("calendar", p.muted), p).on_click(cx.listener(
                    move |b, e: &ClickEvent, w, cx| b.open_when(id, e.position(), w, cx),
                )),
            )
            .when(
                item.schedule.extra_days == 0 && item.schedule != Schedule::default(),
                |s| {
                    s.child(
                        div()
                            .id("schedule-summary")
                            .cursor_pointer()
                            .pr(px(30.))
                            .text_right()
                            .text_xs()
                            .text_color(p.muted)
                            .hover(move |s| s.text_color(p.accent))
                            .child(hours::summary(item.schedule))
                            .on_click(cx.listener(move |b, e: &ClickEvent, w, cx| {
                                b.open_when(id, e.position(), w, cx)
                            })),
                    )
                },
            )
            .child(
                ui::row(
                    "deadline",
                    "Deadline",
                    deadline,
                    svg()
                        .data(FLAG_ICON)
                        .size(px(16.))
                        .text_color(p.muted)
                        .flex_shrink_0(),
                    p,
                )
                .on_click(cx.listener(move |b, e: &ClickEvent, w, cx| {
                    b.edit_field(Field::Deadline(id), e.position(), w, cx)
                })),
            )
            .when(has_boards || item.project.is_some(), |s| {
                let board = item
                    .project
                    .map(|id| self.project_name(id))
                    .filter(|name| !name.is_empty())
                    .unwrap_or("No board");
                s.child(
                    ui::row(
                        "detail-board",
                        "Board",
                        board.to_owned(),
                        icon("folder", p.muted),
                        p,
                    )
                    .on_click(cx.listener(move |b, e: &ClickEvent, _, cx| {
                        b.open(Panel::Boards(Some(id)), e.position(), cx)
                    })),
                )
            })
    }

    pub(in crate::board) fn detail_fields(
        &self,
        d: &Editor,
        item: &Item,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .flex_grow(1.)
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_xs()
                    .text_color(p.muted)
                    .child("Task details")
                    .child(
                        self.action("Close", p, cx, Self::close_details)
                            .text_color(p.ink),
                    )
                    .child(
                        ui::secondary("expand-document", "Expand ↗", p)
                            .text_xs()
                            .on_click(cx.listener(|b, _, w, cx| b.expand_document(w, cx)))
                            .text_color(p.accent),
                    ),
            )
            .child({
                let (id, done) = (item.id, item.done);
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .text_xs()
                    .child(self.action(
                        if done { "Reopen" } else { "Complete" },
                        p,
                        cx,
                        move |b, _, cx| b.write(Change::Complete(id, !done), cx),
                    ))
                    .child(self.priority_action(item, p, cx))
                    .child(self.action("Delete…", p, cx, move |b, w, cx| {
                        b.focus.focus(w, cx);
                        b.open(Panel::ConfirmDelete(id), b.position, cx)
                    }))
            })
            .child(ui::field(&d.title, self.busy(), p))
            .child(self.task_properties(item, p, cx))
            .child(self.notes_view(item.id, d, false, p, cx))
            .child(self.tag_controls(d, p, cx))
            .when_some(self.error.clone(), |s, message| {
                s.child(div().text_xs().text_color(p.accent).child(message))
                    .when(self.details_changed(cx) && !d.session.is_saving(), |s| {
                        s.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .text_xs()
                                .child(self.action("Retry", p, cx, |b, _, cx| {
                                    b.flush_before(cx, |_, _, _| {});
                                }))
                                .child(self.action("Keep editing", p, cx, |b, w, cx| {
                                    if !b.busy() {
                                        b.error = None;
                                        if let Some(d) = b.active_editor() {
                                            d.title.update(cx, |f, cx| f.focus(w, cx));
                                        }
                                        cx.notify();
                                    }
                                }))
                                .child(self.action(
                                    "Discard unsaved changes",
                                    p,
                                    cx,
                                    |b, w, cx| {
                                        if !b.busy() && !b.document_saving() {
                                            b.focus.focus(w, cx);
                                            b.dismiss_details(cx);
                                        }
                                    },
                                )),
                        )
                    })
            })
    }

    fn inspector(
        &self,
        item: &Item,
        d: &Editor,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = item.id;
        let label = |name: &'static str| {
            div()
                .text_color(p.muted)
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .child(name)
        };
        let row = |key: &'static str, value: String| {
            div()
                .id(key)
                .cursor_pointer()
                .flex()
                .flex_col()
                .gap_1()
                .rounded_md()
                .p_2()
                .hover(move |s| s.bg(p.line))
                .child(label(key))
                .child(value)
        };
        let status = item.project.zip(item.column).and_then(|(id, col)| {
            self.projects
                .iter()
                .find(|b| b.id == id)?
                .columns
                .iter()
                .find(|c| c.id == col)
                .map(|c| (id, c.name.clone()))
        });
        let section = div()
            .id("document-inspector")
            .size_full()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(self.task_properties(item, p, cx))
            .child(self.priority_action(item, p, cx))
            .when_some(status, |s, (board, name)| {
                s.child(
                    ui::row(
                        "document-column",
                        "Column",
                        name,
                        icon("folder", p.muted),
                        p,
                    )
                    .on_click(cx.listener(move |b, e: &ClickEvent, _, cx| {
                        b.open(Panel::MoveCard(board, id), e.position(), cx)
                    })),
                )
            })
            .child(
                div()
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(label("Tags"))
                    .child(self.tag_controls(d, p, cx)),
            )
            .child(div().mx_2().h(px(1.)).bg(p.line))
            .when_some(item.parent, |s, parent| {
                s.child(
                    row("Parent goal", self.item(parent).title.clone()).on_click(cx.listener(
                        move |b, e: &ClickEvent, _, cx| {
                            b.open(Panel::Inspect(parent, None), e.position(), cx)
                        },
                    )),
                )
            })
            .child(
                div()
                    .px_2()
                    .pt_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(label("Subtasks"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.muted)
                            .child(format!("{} / {}", item.progress.0, item.progress.1)),
                    ),
            )
            .when(item.progress.1 > 0, |s| {
                s.child(
                    div().mx_2().h(px(4.)).rounded_full().bg(p.line).child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(p.accent)
                            .w(relative(item.progress.0 as f32 / item.progress.1 as f32)),
                    ),
                )
            })
            .children(children(&self.items, TaskId(id)).map(|child| {
                let cid = child.id;
                div()
                    .flex()
                    .gap_1()
                    .items_center()
                    .child(self.tick(child, p, cx))
                    .child(
                        div()
                            .id(("open-child", cid as u64))
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .when(child.done, |s| s.line_through().text_color(p.muted))
                            .hover(move |s| s.text_color(p.accent))
                            .child(child.title.clone())
                            .on_click(cx.listener(move |b, e: &ClickEvent, _, cx| {
                                b.open(Panel::Inspect(cid, None), e.position(), cx)
                            })),
                    )
            }))
            .child(
                self.action("＋ Add subtask", p, cx, move |b, w, cx| {
                    b.position = w.mouse_position();
                    b.add_child(id, w, cx)
                })
                .text_color(p.accent),
            );
        section.overflow_y_scrollbar()
    }

    pub(in crate::board) fn document(
        &self,
        item: &Item,
        d: &Editor,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let narrow = w.viewport_size().width < px(800.);
        let show = d.sidebar.unwrap_or(!narrow);
        let id = item.id;
        let bar = div()
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(p.line)
            .px_3()
            .py_3()
            .text_sm()
            .child(self.action("← Back", p, cx, |b, w, cx| b.leave_document(false, w, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(p.muted)
                    .child(if narrow {
                        String::new()
                    } else {
                        format!("{}   /   {}", self.page.title(), item.title)
                    }),
            )
            .when_some(self.error.clone(), |s, message| {
                s.child(div().text_xs().text_color(p.accent).child(message))
            })
            .child(self.action(
                if show { "Hide details" } else { "Details" },
                p,
                cx,
                move |b, _, cx| {
                    if let Some((_, d)) = &mut b.editors.full {
                        d.sidebar = Some(!show);
                        cx.notify()
                    }
                },
            ))
            .child(self.action("Compact", p, cx, |b, w, cx| b.leave_document(true, w, cx)))
            .child(self.action("•••", p, cx, move |b, w, cx| {
                b.open(Panel::Menu(id), w.mouse_position(), cx)
            }));
        let main = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .max_w(px(920.))
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .px(if narrow { px(18.) } else { px(40.) })
                    .pt(if narrow { px(20.) } else { px(35.) })
                    .pb_5()
                    .child(
                        document_field(
                            "document-title",
                            d.title.read(cx).focus_handle(cx).is_focused(w),
                            p,
                        )
                        .flex()
                        .items_center()
                        .pl(px(5.))
                        .gap_1()
                        .child(self.tick(item, p, cx))
                        .child(
                            div().flex_1().min_w_0().child(
                                Input::new(&d.title)
                                    .disabled(self.busy())
                                    .bordered(false)
                                    .appearance(false)
                                    .text_size(px(if narrow { 20. } else { 26. }))
                                    .font_weight(FontWeight::SEMIBOLD),
                            ),
                        ),
                    )
                    .child(self.notes_view(id, d, true, p, cx)),
            );
        div()
            .id("document")
            .capture_key_down(cx.listener(Self::document_keys))
            .capture_action(
                cx.listener(|b, _: &gpui_kit::base::input::Escape, w, cx| b.finish_edit(w, cx)),
            )
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .bg(p.paper)
            .child(bar)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(main)
                    .when(show, |s| {
                        s.child(
                            div()
                                .w(px(286.))
                                .h_full()
                                .flex_shrink_0()
                                .bg(p.wash)
                                .border_l_1()
                                .border_color(p.line)
                                .when(narrow, |s| {
                                    s.absolute().right_0().top_0().occlude().shadow_lg()
                                })
                                .child(self.inspector(item, d, p, cx)),
                        )
                    }),
            )
    }
}
