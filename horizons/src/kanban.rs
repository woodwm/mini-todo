use super::*;
use calendar::Dragged;
use store::Column;

const COLORS: [u32; 6] = [0x7588ab, 0xd89a46, 0x9b79c5, 0x4989b8, 0x449c80, 0xd36e58];
fn color(c: &Column) -> Rgba {
    rgb(COLORS[c.color % COLORS.len()])
}

impl Board {
    pub(super) fn project(&self, id: i64) -> &Project {
        self.projects
            .iter()
            .find(|b| b.id == id)
            .expect("visible board")
    }
    pub(super) fn column(&self, board: i64, col: i64) -> &Column {
        self.project(board)
            .columns
            .iter()
            .find(|c| c.id == col)
            .expect("visible column")
    }
    pub(super) fn active_column(&self, id: i64) -> Option<i64> {
        let (board, col) = self.adding_card?;
        (board == id
            && !self.lists.contains(&id)
            && self
                .project(id)
                .columns
                .iter()
                .any(|c| c.id == col && !c.collapsed))
        .then_some(col)
    }
    pub(super) fn view_switch(&self, id: i64, p: Palette, cx: &mut Context<Self>) -> Div {
        div().flex().p_1().rounded_md().bg(p.wash).children(
            ["Board", "List"].into_iter().enumerate().map(|(i, label)| {
                let list = i == 1;
                div()
                    .id(label)
                    .cursor_pointer()
                    .rounded_md()
                    .px_2()
                    .py_1()
                    .text_xs()
                    .text_color(p.muted)
                    .when(self.lists.contains(&id) == list, |s| {
                        s.bg(p.paper)
                            .text_color(p.ink)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(label)
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if this.busy {
                            return;
                        }
                        if list {
                            this.lists.insert(id);
                        } else {
                            this.lists.remove(&id);
                        }
                        this.adding_card = None;
                        this.focus.focus(w, cx);
                        cx.notify()
                    }))
            }),
        )
    }
    pub(super) fn save_column(
        &mut self,
        id: i64,
        col: Option<i64>,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let mut cols = self.project(id).columns.clone();
        if cols
            .iter()
            .any(|c| Some(c.id) != col && c.name.to_lowercase() == name.to_lowercase())
        {
            self.error = Some("Choose a different column name".into());
            cx.notify();
            return;
        }
        if let Some(col) = col {
            cols.iter_mut().find(|c| c.id == col).unwrap().name = name;
        } else {
            cols.push(Column {
                id: mini_todo_core::ids::new_id(),
                name,
                color: cols.len() % COLORS.len(),
                collapsed: false,
            });
        }
        self.write(Change::Layout(id, cols, vec![]), cx)
    }
    fn update_column(
        &mut self,
        id: i64,
        col: i64,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Vec<Column>, usize),
    ) {
        let mut columns = self.project(id).columns.clone();
        let index = columns.iter().position(|c| c.id == col).unwrap();
        edit(&mut columns, index);
        self.write(Change::Layout(id, columns, vec![]), cx)
    }
    pub(super) fn column_panel(&self, panel: Panel, p: Palette, cx: &mut Context<Self>) -> Div {
        let body = div().flex().flex_col().gap_2();
        match panel {
            Panel::ColumnName(_, _) | Panel::Deadline(_) => body
                .child(match panel {
                    Panel::ColumnName(_, None) => "New column",
                    Panel::Deadline(_) => "Deadline · YYYY-MM-DD",
                    _ => "Rename column",
                })
                .child(Input::new(&self.input).disabled(self.busy))
                .when(matches!(panel, Panel::Deadline(_)), |s| {
                    s.child(
                        div()
                            .text_xs()
                            .text_color(p.muted)
                            .child("Leave blank to remove the deadline."),
                    )
                })
                .when_some(self.error.clone(), |s, e| {
                    s.child(div().text_xs().text_color(p.accent).child(e))
                })
                .child(
                    self.action("Save", p, cx, |this, _, cx| this.save(cx))
                        .text_color(p.accent),
                ),
            Panel::MoveCard(board, item) => {
                body.child("Move to column")
                    .children(self.project(board).columns.iter().map(|col| {
                        let id = col.id;
                        div()
                            .id(("target", id as u64))
                            .p_2()
                            .cursor_pointer()
                            .rounded_md()
                            .hover(move |s| s.bg(p.wash))
                            .child(col.name.clone())
                            .when(self.item(item).column == Some(id), |s| {
                                s.text_color(p.accent).child("  ✓")
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.item(item).column != Some(id) {
                                    this.write(Change::Assign(item, Some((board, Some(id)))), cx)
                                } else {
                                    this.panel = None;
                                    cx.notify()
                                }
                            }))
                    }))
            }
            Panel::RemoveColumn(id, col) => {
                let next = self
                    .project(id)
                    .columns
                    .iter()
                    .find(|c| c.id != col)
                    .unwrap();
                body.child(format!("Delete “{}”?", self.column(id, col).name))
                    .child(format!(
                        "Its cards will move to “{}” and keep their dates.",
                        next.name
                    ))
                    .child(self.action("Delete column", p, cx, move |this, _, cx| {
                        this.update_column(id, col, cx, |cols, i| {
                            cols.remove(i);
                        })
                    }))
                    .child(self.action("Cancel", p, cx, |this, _, cx| {
                        this.panel = None;
                        cx.notify()
                    }))
            }
            Panel::ColumnMenu(id, col) => {
                let columns = &self.project(id).columns;
                let index = columns.iter().position(|c| c.id == col).unwrap();
                body.child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(columns[index].name.clone()),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .p_1()
                        .children(COLORS.into_iter().enumerate().map(|(i, tint)| {
                            div()
                                .id(("tint", i))
                                .size(px(26.))
                                .rounded_full()
                                .cursor_pointer()
                                .bg(rgb(tint))
                                .flex()
                                .justify_center()
                                .items_center()
                                .when(i == columns[index].color, |s| {
                                    s.text_color(rgb(0xffffff)).child("✓")
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.update_column(id, col, cx, |cols, k| cols[k].color = i)
                                }))
                        })),
                )
                .child(self.action("Rename column", p, cx, move |this, w, cx| {
                    this.open(
                        Panel::ColumnName(id, Some(col)),
                        Horizon::Inbox,
                        this.position,
                        w,
                        cx,
                    )
                }))
                .when(index > 0, |s| {
                    s.child(self.action("Move left", p, cx, move |this, _, cx| {
                        this.update_column(id, col, cx, |cols, i| cols.swap(i, i - 1))
                    }))
                })
                .when(index + 1 < columns.len(), |s| {
                    s.child(self.action("Move right", p, cx, move |this, _, cx| {
                        this.update_column(id, col, cx, |cols, i| cols.swap(i, i + 1))
                    }))
                })
                .child(self.action(
                    if columns[index].collapsed {
                        "Expand"
                    } else {
                        "Collapse"
                    },
                    p,
                    cx,
                    move |this, _, cx| {
                        this.update_column(id, col, cx, |cols, i| {
                            cols[i].collapsed = !cols[i].collapsed
                        })
                    },
                ))
                .when(columns.len() > 1, |s| {
                    s.child(self.action("Delete column…", p, cx, move |this, w, cx| {
                        this.open(
                            Panel::RemoveColumn(id, col),
                            Horizon::Inbox,
                            this.position,
                            w,
                            cx,
                        )
                    }))
                })
            }
            _ => unreachable!(),
        }
    }
    fn card(&self, item: &Item, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let (id, lane) = (item.id, item.lane);
        let (done, total) = item.progress;
        let mut info = vec![];
        if let Some(day) = item.period {
            info.push(format!("{} · {}", calendar::name(lane), lane.subtitle(day)));
        } else if lane == Horizon::Lifetime {
            info.push("Lifetime".into());
        }
        if item.schedule != Schedule::default() {
            info.push(hours::summary(item.schedule));
        }
        div()
            .id(("card", id as u64))
            .rounded_lg()
            .p_3()
            .mb_2()
            .bg(p.paper)
            .border_1()
            .border_color(p.line)
            .cursor_pointer()
            .hover(move |s| s.border_color(p.muted))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_1()
                    .child(self.tick(item, p, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .pt(px(2.))
                            .font_weight(FontWeight::MEDIUM)
                            .when(item.done, |s| s.text_color(p.muted).line_through())
                            .child(item.title.clone()),
                    ),
            )
            .when(!info.is_empty(), |s| {
                s.child(
                    div()
                        .mt_1()
                        .text_xs()
                        .text_color(p.muted)
                        .child(info.join(" · ")),
                )
            })
            .when_some(item.deadline, |s, day| {
                s.child(
                    div()
                        .mt_1()
                        .text_xs()
                        .text_color(if day < today_date() && !item.done {
                            p.accent
                        } else {
                            p.muted
                        })
                        .child(format!("Due {}", day.format("%-d %b %Y"))),
                )
            })
            .when(total > 0, |s| {
                s.child(
                    div()
                        .mt_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_xs()
                        .text_color(p.muted)
                        .child(format!("{done}/{total} steps"))
                        .child(
                            div().flex_1().h(px(4.)).rounded_md().bg(p.line).child(
                                div()
                                    .h_full()
                                    .rounded_md()
                                    .bg(p.accent)
                                    .w(relative(done as f32 / total as f32)),
                            ),
                        ),
                )
                .children(
                    self.items
                        .iter()
                        .filter(|child| child.parent == Some(id))
                        .take(2)
                        .map(|child| {
                            div()
                                .mt_1()
                                .text_xs()
                                .truncate()
                                .text_color(p.muted)
                                .child(format!(
                                    "{}  {}",
                                    if child.done { "✓" } else { "○" },
                                    child.title
                                ))
                        }),
                )
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, w, cx| {
                    this.open(Panel::Menu(id), lane, e.position, w, cx)
                }),
            )
            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                this.open(Panel::Inspect(id), lane, e.position(), w, cx)
            }))
            .on_drag(Dragged(id, item.title.clone()), |drag, _, _, cx| {
                cx.new(|_| drag.clone())
            })
    }
    fn stack(
        &self,
        board: i64,
        column: &Column,
        width: Pixels,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let col = column.id;
        let items = self
            .items
            .iter()
            .filter(|i| i.project == Some(board) && i.column == Some(col));
        let count = items.clone().count();
        let tint = color(column);
        let title = div()
            .flex()
            .items_center()
            .gap_1()
            .mb_2()
            .child(
                div()
                    .id(("fold", col as u64))
                    .cursor_pointer()
                    .text_color(p.muted)
                    .p_1()
                    .child(if column.collapsed { "▸" } else { "▾" })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.update_column(board, col, cx, |cols, i| {
                            cols[i].collapsed = !cols[i].collapsed
                        })
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(column.name.clone()),
            )
            .child(div().text_color(p.muted).text_xs().child(count.to_string()))
            .child(
                div()
                    .id(("options", col as u64))
                    .cursor_pointer()
                    .p_1()
                    .rounded_md()
                    .hover(move |s| s.bg(p.line))
                    .child("•••")
                    .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                        this.open(
                            Panel::ColumnMenu(board, col),
                            Horizon::Inbox,
                            e.position(),
                            w,
                            cx,
                        )
                    })),
            );
        let stack = div()
            .id(("stack", col as u64))
            .flex()
            .flex_col()
            .w(width)
            .flex_shrink_0()
            .rounded_lg()
            .bg(p.wash)
            .border_t_2()
            .border_color(tint)
            .p_2()
            .child(title)
            .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.line).border_color(p.accent))
            .on_drop(cx.listener(move |this, d: &Dragged, _, cx| {
                let item = this.item(d.0);
                if item.project != Some(board) || item.column != Some(col) {
                    this.write(Change::Assign(d.0, Some((board, Some(col)))), cx)
                }
            }));
        if column.collapsed {
            return stack.w(px(180.)).h(px(54.));
        }
        let add = if self.active_column(board) == Some(col) {
            div()
                .mb_2()
                .child(Input::new(&self.capture))
                .into_any_element()
        } else {
            div()
                .id(("add-card", col as u64))
                .p_2()
                .rounded_md()
                .text_color(p.muted)
                .cursor_pointer()
                .hover(move |s| s.bg(p.line).text_color(p.ink))
                .child("＋ Add card")
                .on_click(cx.listener(move |this, _, w, cx| {
                    if this.busy {
                        return;
                    }
                    this.adding_card = Some((board, col));
                    this.capture.update(cx, |field, cx| field.focus(w, cx));
                    cx.notify()
                }))
                .into_any_element()
        };
        stack
            .h_full()
            .child(
                div()
                    .id(("cards", col as u64))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(items.map(|item| self.card(item, p, cx))),
            )
            .child(add)
    }

    pub(super) fn kanban(
        &self,
        id: i64,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let viewport = w.viewport_size().width;
        let sidebar = if self.sidebar && viewport >= px(1120.) {
            px(160.)
        } else {
            px(0.)
        };
        let count = self.project(id).columns.len() as f32;
        let width = ((viewport - sidebar - px(32.) - px(12.) * (count - 1.)) / count)
            .clamp(px(186.), px(290.));
        let stacks = self
            .project(id)
            .columns
            .iter()
            .map(|col| self.stack(id, col, width, p, cx))
            .collect::<Vec<_>>();
        div()
            .id(("kanban", id as u64))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .items_start()
            .gap_3()
            .pb_4()
            .overflow_x_scroll()
            .children(stacks)
    }
}
