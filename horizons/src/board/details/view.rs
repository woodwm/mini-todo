use super::super::date_help::help_line;
use super::super::popover::anchor::{AnchorSource, Hang};
use super::super::popover::raised::Raised;
use super::*;
use bearing_core::service::{TaskId, children};

const FLAG_ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 21V4c5-4 9 4 15 0v10c-6 4-10-4-15 0"/></svg>"#;

fn show_document_inspector(editor: &Editor, window: &Window) -> bool {
    editor
        .sidebar
        .unwrap_or(view_size(window).width >= px(800.))
}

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
            .text_body()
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
                        .text_detail()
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
                .text_detail()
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
                                .aria_label("Notes")
                                .disabled(self.busy())
                                .bordered(false)
                                .appearance(false)
                                .font_family(".SystemUIFont")
                                .h(relative(1.))
                                .text_reading(),
                        ),
                );
        } else if d.editing {
            container = container.child(
                div().flex_1().min_h_0().child(
                    Textarea::new(&d.notes)
                        .aria_label("Notes")
                        .disabled(self.busy())
                        .h(relative(1.)),
                ),
            );
        } else {
            let view = gpui_kit::base::TextView::markdown(
                ("notes-preview", id as u64),
                d.notes.read(cx).value(),
            )
            .selectable(true)
            .scrollable(false)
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

    fn show_board_property(&self, item: &Item) -> bool {
        item.project.is_some() || self.planner.open_boards().next().is_some()
    }

    fn task_column(&self, item: &Item) -> Option<(i64, &str)> {
        let (board, column) = item.project.zip(item.column)?;
        let board = self.planner.project(board)?;
        let column = board
            .columns
            .iter()
            .find(|candidate| candidate.id == column)?;
        Some((board.id, &column.name))
    }

    pub(in crate::board) fn detail_picker(
        &self,
        window: &Window,
    ) -> Option<(&Panel, &'static str)> {
        let panel = self.editors.panel()?;
        let (task, row) = match *panel {
            Panel::InspectMenu(id, _) => (id, "detail-actions"),
            Panel::When(id, _) => (id, "detail-when"),
            Panel::Field(Field::Deadline(id), _) => (id, "detail-deadline"),
            Panel::Boards(Some(id)) if self.show_board_property(self.item(id)) => {
                (id, "detail-board")
            }
            Panel::MoveCard(_, id) if self.task_column(self.item(id)).is_some() => {
                (id, "document-column")
            }
            _ => return None,
        };
        if let Some(Panel::Inspect(id, _)) = self.editors.inspector() {
            return (*id == task && row != "document-column").then_some((panel, row));
        }
        let (id, editor) = self.editors.full.as_ref()?;
        (*id == task && show_document_inspector(editor, window)).then_some((panel, row))
    }

    /// Whether task details for `id` are on screen, or about to be, with their When row.
    pub(in crate::board) fn has_when_row(&self, id: i64, window: &Window) -> bool {
        if let Some((task, editor)) = &self.editors.full {
            return *task == id && show_document_inspector(editor, window);
        }
        [self.editors.panel(), self.editors.inspector()]
            .into_iter()
            .any(|panel| matches!(panel, Some(Panel::Inspect(task, _)) if *task == id))
    }

    fn detail_property_row(
        &self,
        key: &'static str,
        row: Stateful<Div>,
        compact: bool,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let panel = self
            .detail_picker(window)
            .filter(|(_, active)| *active == key && compact == self.editors.inspector().is_some());
        let row = row
            .debug_selector(move || key.into())
            .aria_expanded(panel.is_some());
        div()
            .relative()
            .map(|s| {
                // The When row holds the field for its own picker.
                if key == "detail-when" && panel.is_some() {
                    s.child(Raised::new(row, self.editors.when_row.clone()))
                } else {
                    s.child(row)
                }
            })
            .when_some(panel, |s, (panel, _)| {
                s.child(self.property_popover(panel, p, window, cx))
            })
    }

    fn deadline_row(
        &self,
        item: &Item,
        d: &Editor,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = item.id;
        let dirty = d.deadline.read(cx).value().as_ref() != deadline_text(item.deadline);
        div()
            .id("deadline-row")
            .px_2()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        svg()
                            .data(FLAG_ICON)
                            .size(px(16.))
                            .text_color(p.muted)
                            .flex_shrink_0(),
                    )
                    .child("Deadline")
                    .child(
                        self.date_field(&d.deadline, deadline_text(item.deadline), false, p, cx)
                            .debug_selector(|| "deadline-input".into())
                            .flex_1()
                            .min_w_0(),
                    )
                    .child(
                        div()
                            .id("deadline-calendar-button")
                            .debug_selector(|| "deadline-calendar-button".into())
                            .role(Role::Button)
                            .map(|s| ui::keyboard_control(s, p))
                            .aria_label("Choose deadline from calendar")
                            .aria_expanded(matches!(self.editors.panel(), Some(Panel::Field(Field::Deadline(task), _)) if *task == id))
                            .tooltip(planning::hint("Choose deadline from calendar"))
                            .size(px(28.))
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.wash))
                            .child(icon("calendar", p.muted))
                            .on_click(cx.listener(move |b, e: &ClickEvent, w, cx| {
                                b.edit_field(Field::Deadline(id), e.position(), w, cx)
                            })),
                    )
                    .when(dirty, |s| {
                        s.child(
                            ui::secondary("apply-inline-deadline", "Apply", p)
                                .aria_label("Apply deadline")
                                .debug_selector(|| "apply-inline-deadline".into())
                                .text_color(p.accent)
                                .on_click(cx.listener(move |b, _, _, cx| b.apply_inline_deadline(id, cx))),
                        )
                    }),
            )
    }

    /// The task's date, or the draft and its text field while the picker is open below.
    fn when_row(
        &self,
        item: &Item,
        compact: bool,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = item.id;
        let open = self.detail_picker(window).filter(|(_, row)| {
            *row == "detail-when" && compact == self.editors.inspector().is_some()
        });
        let Some((Panel::When(_, plan), _)) = open else {
            let when = planning::item_when(item, today_date());
            return ui::row("when", "When", when, icon("calendar", p.muted), p).on_click(
                cx.listener(move |b, e: &ClickEvent, w, cx| b.open_when(id, e.position(), w, cx)),
            );
        };
        let field = plan.typable().then(|| self.when_field(plan, p, cx));
        let symbol = icon("calendar", p.accent);
        ui::row_with_field("when", "When", plan.label(cx), symbol, p, true, field)
            .track_focus(&plan.rows[0])
            .on_click(cx.listener(|b, _, w, cx| b.edit_when(w, cx)))
    }

    fn task_properties(
        &self,
        item: &Item,
        d: &Editor,
        compact: bool,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = item.id;
        let when_row = self.when_row(item, compact, p, window, cx);
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_1()
            .child(self.detail_property_row("detail-when", when_row, compact, p, window, cx))
            .when(
                item.schedule.extra_days == 0 && item.schedule != Schedule::default(),
                |s| {
                    s.child(
                        div()
                            .id("schedule-summary")
                            .role(Role::Label)
                            .aria_label(hours::summary(item.schedule))
                            .aria_value(hours::summary(item.schedule))
                            .cursor_pointer()
                            .pr(px(30.))
                            .text_right()
                            .text_detail()
                            .text_color(p.muted)
                            .hover(move |s| s.text_color(p.accent))
                            .child(hours::summary(item.schedule))
                            .on_click(cx.listener(move |b, e: &ClickEvent, w, cx| {
                                b.open_when(id, e.position(), w, cx)
                            })),
                    )
                },
            )
            .child(self.detail_property_row(
                "detail-deadline",
                self.deadline_row(item, d, p, cx),
                compact,
                p,
                window,
                cx,
            ))
            .child(self.reminder_row(item, p, cx))
            .when(self.show_board_property(item), |s| {
                let board = item
                    .project
                    .map(|id| self.project_name(id))
                    .filter(|name| !name.is_empty())
                    .unwrap_or("No board");
                let row = ui::row(
                    "detail-board",
                    "Board",
                    board.to_owned(),
                    icon("folder", p.muted),
                    p,
                )
                .on_click(cx.listener(move |b, e: &ClickEvent, _, cx| {
                    b.open(Panel::Boards(Some(id)), e.position(), cx)
                }));
                s.child(self.detail_property_row("detail-board", row, compact, p, window, cx))
            })
    }

    fn detail_title(&self, item: &Item, d: &Editor, p: Palette, cx: &mut Context<Self>) -> Div {
        let id = item.id;
        let complete = if item.done {
            "Reopen task"
        } else {
            "Complete task"
        };
        let (priority, symbol) = if item.priority {
            ("Remove priority", icon("star-fill", p.accent))
        } else {
            ("Mark priority", icon("star", p.muted))
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                self.tick(item, p, cx)
                    .aria_label(complete)
                    .tooltip(planning::hint(complete))
                    .debug_selector(|| "details-completion".into()),
            )
            .child(ui::named_field(&d.title, "Task title", self.busy(), p).flex_1())
            .child(
                ui::icon_button("details-priority", priority, symbol, p)
                    .aria_toggled(if item.priority {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .debug_selector(|| "details-priority".into())
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.write(Change::Priority(id, !b.item(id).priority), cx)
                    })),
            )
    }

    pub(in crate::board) fn detail_fields(
        &self,
        d: &Editor,
        item: &Item,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = item.id;
        let more = ui::icon_button(
            "details-more",
            "More task actions",
            icon("ellipsis", p.muted),
            p,
        )
        // For the confirmation that its menu can open.
        .anchor_source(&self.editors.anchors, "details-more", Hang::Control)
        .on_click(cx.listener(move |b, e: &ClickEvent, w, cx| {
            if !b.busy() {
                let focus = cx.focus_handle();
                focus.focus(w, cx);
                b.open(Panel::InspectMenu(id, focus), e.position(), cx);
            }
        }));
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
                    .gap_2()
                    .text_detail()
                    .text_color(p.muted)
                    .child(div().min_w_0().truncate().child("Task details"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_shrink_0()
                            .gap_1()
                            .child(
                                ui::icon_button(
                                    "expand-document",
                                    "Expand task details",
                                    icon("maximize", p.muted),
                                    p,
                                )
                                .debug_selector(|| "expand-document".into())
                                .on_click(cx.listener(|b, _, w, cx| b.expand_document(w, cx))),
                            )
                            .child(self.detail_property_row(
                                "detail-actions",
                                more,
                                true,
                                p,
                                window,
                                cx,
                            ))
                            .child(
                                ui::icon_button(
                                    "close-details",
                                    "Close task details",
                                    icon("close", p.muted),
                                    p,
                                )
                                .debug_selector(|| "close-details".into())
                                .on_click(cx.listener(|b, _, w, cx| b.close_details(w, cx))),
                            ),
                    ),
            )
            .child(self.detail_title(item, d, p, cx))
            .child(self.task_properties(item, d, true, p, window, cx))
            .child(self.notes_view(item.id, d, false, p, cx))
            .children(self.tag_controls(d, p, cx))
            .when_some(self.error.clone(), |s, message| {
                let line = div().text_detail().text_color(p.accent);
                s.child(ui::readable(line, "details-error", message)).when(
                    self.details_changed(cx) && !d.session.is_saving(),
                    |s| {
                        s.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .text_detail()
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
                    },
                )
            })
    }

    fn inspector(
        &self,
        item: &Item,
        d: &Editor,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = item.id;
        let label = |name: &'static str| {
            div()
                .text_color(p.muted)
                .text_detail()
                .font_weight(FontWeight::SEMIBOLD)
                .child(name)
        };
        let row = |key: &'static str, value: String| {
            div()
                .id(key)
                .role(Role::Button)
                .aria_label(format!("Open {} {value}", key.to_lowercase()))
                .map(|s| ui::keyboard_control(s, p))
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
        let section = div()
            .id("document-inspector")
            .size_full()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .text_body()
            .child(self.task_properties(item, d, false, p, window, cx))
            .child(self.priority_action(item, p, cx))
            .when_some(self.task_column(item), |s, (board, name)| {
                let row = ui::row(
                    "document-column",
                    "Column",
                    name.to_owned(),
                    icon("folder", p.muted),
                    p,
                )
                .on_click(cx.listener(move |b, e: &ClickEvent, _, cx| {
                    b.open(Panel::MoveCard(board, id), e.position(), cx)
                }));
                s.child(self.detail_property_row("document-column", row, false, p, window, cx))
            })
            .child(
                div()
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(label("Tags"))
                            .when(!d.editing_tags, |s| s.child(self.tag_button(d, p, cx))),
                    )
                    .children(self.tag_controls(d, p, cx)),
            )
            .child(div().mx_2().h(px(1.)).bg(p.line))
            .when_some(item.parent, |s, parent| {
                s.child(
                    row("Parent goal", self.item(parent).title.clone()).on_click(cx.listener(
                        move |b, e: &ClickEvent, w, cx| {
                            b.open_related_task(parent, e.position(), w, cx)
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
                    .when(item.progress.1 > 0, |s| {
                        s.child(
                            div()
                                .text_detail()
                                .text_color(p.muted)
                                .child(format!("{} of {}", item.progress.0, item.progress.1)),
                        )
                    }),
            )
            .children(children(self.planner.items(), TaskId(id)).map(|child| {
                let cid = child.id;
                div()
                    .flex()
                    .gap_1()
                    .items_center()
                    .child(self.tick(child, p, cx))
                    .child(
                        div()
                            .id(("open-child", cid as u64))
                            .role(Role::Button)
                            .aria_label(format!("Open subtask {}", child.title))
                            .map(|s| ui::keyboard_control(s, p))
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .when(child.done, |s| s.line_through().text_color(p.muted))
                            .hover(move |s| s.text_color(p.accent))
                            .child(child.title.clone())
                            .on_click(cx.listener(move |b, e: &ClickEvent, w, cx| {
                                b.open_related_task(cid, e.position(), w, cx)
                            })),
                    )
            }))
            .child(self.add_child_button(item, p, cx));
        section.overflow_y_scrollbar()
    }

    /// The full editor's controls, which take the toolbar's place in the title row:
    /// Back, the name, and the buttons.
    pub(in crate::board) fn document_bar(
        &self,
        item: &Item,
        d: &Editor,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> (Stateful<Div>, Div, Div) {
        let narrow = view_size(w).width < px(800.);
        let show = show_document_inspector(d, w);
        let id = item.id;
        let back = self
            .action("← Back", p, cx, |b, w, cx| b.leave_document(false, w, cx))
            .aria_label("Back")
            .debug_selector(|| "document-back".into());
        let name = div()
            .flex()
            .items_center()
            .gap_2()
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
                let line = div()
                    .min_w_0()
                    .truncate()
                    .text_detail()
                    .text_color(p.accent);
                s.child(ui::readable(line, "document-error", message))
            });
        let buttons = div()
            .flex()
            .items_center()
            .gap_2()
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
            .child(self.action("Compact view", p, cx, |b, w, cx| {
                b.leave_document(true, w, cx)
            }))
            .child(
                self.action("•••", p, cx, move |b, w, cx| {
                    b.open(Panel::Menu(id), w.mouse_position(), cx)
                })
                .aria_label("More task actions")
                .debug_selector(|| "document-more".into())
                .anchor_source(
                    &self.editors.anchors,
                    "document-more",
                    Hang::Control,
                ),
            );
        (back, name, buttons)
    }

    pub(in crate::board) fn document(
        &self,
        item: &Item,
        d: &Editor,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let narrow = view_size(w).width < px(800.);
        let show = show_document_inspector(d, w);
        let id = item.id;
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
                        .debug_selector(|| "document-title-area".into())
                        .flex()
                        .items_center()
                        .pl(px(5.))
                        .gap_1()
                        .child(self.tick(item, p, cx))
                        .child(
                            div().flex_1().min_w_0().child(
                                Input::new(&d.title)
                                    .aria_label("Task title")
                                    .disabled(self.busy())
                                    .bordered(false)
                                    .appearance(false)
                                    .map(|s| {
                                        if narrow {
                                            s.text_heading()
                                        } else {
                                            s.text_display()
                                        }
                                    })
                                    .font_weight(FontWeight::SEMIBOLD),
                            ),
                        ),
                    )
                    .child(self.notes_view(id, d, true, p, cx)),
            );
        div()
            .id("document")
            .capture_key_down(cx.listener(Self::document_keys))
            // Escape in an open picker's field closes the picker, not the document.
            .capture_action(cx.listener(|b, _: &gpui_kit::base::input::Escape, w, cx| {
                if b.editors.panel().is_none() {
                    b.finish_edit(w, cx)
                }
            }))
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .bg(p.paper)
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
                                .child(self.inspector(item, d, p, w, cx)),
                        )
                    }),
            )
            // The document covers the status bar, so date help runs along its foot. A save
            // error, shown above, takes its place as it does there.
            .when_some(
                self.date_help(w, cx).filter(|_| self.error.is_none()),
                |s, help| {
                    s.child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .flex()
                            .px_4()
                            .py_1()
                            .bg(p.paper)
                            .border_t_1()
                            .border_color(p.line)
                            .child(help_line(help, p)),
                    )
                },
            )
    }
}
