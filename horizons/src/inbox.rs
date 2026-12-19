use super::*;
impl Board {
    pub(super) fn inbox_count(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.lane == Horizon::Inbox && !i.done)
            .count()
    }

    pub(super) fn capture_item(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.panel.is_some() || self.page != Page::Inbox {
            return;
        }
        let title = self.capture.read(cx).value().trim().to_owned();
        if title.is_empty() {
            return;
        }
        self.write(
            Change::Create(title, Placement::new(Horizon::Inbox, today_date()), None),
            cx,
        )
    }

    fn inbox_row(&self, item: &Item, p: Palette, cx: &mut Context<Self>) -> Div {
        let id = item.id;
        div()
            .flex()
            .items_center()
            .gap_1()
            .py_2()
            .border_b_1()
            .border_color(p.line)
            .child(div().flex_1().min_w_0().child(self.row(item, p, cx)))
            .when(!item.done, |s| {
                s.child(
                    div()
                        .id(("today", id as u64))
                        .cursor_pointer()
                        .text_xs()
                        .text_color(p.muted)
                        .p_2()
                        .rounded_md()
                        .hover(move |s| s.bg(p.wash).text_color(p.accent))
                        .child("Today")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.write(
                                Change::Edit(
                                    id,
                                    this.item(id).title.clone(),
                                    Placement::new(Horizon::Today, today_date()),
                                ),
                                cx,
                            )
                        })),
                )
            })
            .child(
                div()
                    .id(("schedule", id as u64))
                    .cursor_pointer()
                    .text_xs()
                    .text_color(p.accent)
                    .p_2()
                    .rounded_md()
                    .hover(move |s| s.bg(p.wash))
                    .child("Plan…")
                    .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                        this.open(Panel::Edit(id), Horizon::Inbox, e.position(), w, cx)
                    })),
            )
    }
    pub(super) fn inbox_page(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let count = self.inbox_count();
        let items = self.items.iter().rev().filter(|i| i.lane == Horizon::Inbox);
        let completed = items.clone().filter(|i| i.done).count();
        let heading = div()
            .flex()
            .items_center()
            .justify_between()
            .mb_4()
            .child(
                div()
                    .font_family("Georgia")
                    .text_size(px(28.))
                    .line_height(px(36.))
                    .child("Unscheduled"),
            )
            .child(
                div()
                    .text_color(p.muted)
                    .text_xs()
                    .child(format!("{count} open")),
            );
        let capture = div()
            .flex()
            .items_center()
            .gap_2()
            .mb_3()
            .child(div().flex_1().min_w_0().child(Input::new(&self.capture)))
            .child(
                div()
                    .id("capture")
                    .cursor_pointer()
                    .rounded_md()
                    .bg(p.wash)
                    .text_color(p.accent)
                    .px_4()
                    .py_2()
                    .hover(move |s| s.bg(p.line))
                    .child("Add")
                    .on_click(cx.listener(|this, _, _, cx| this.capture_item(cx))),
            );
        let marker = if self.show_completed { "▾" } else { "▸" };
        let list = div()
            .id("inbox-items")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pb_4()
            .when(count == 0, |s| {
                s.child(
                    div()
                        .py_5()
                        .text_color(p.muted)
                        .child("Your inbox is clear. Add an idea here and choose a date later."),
                )
            })
            .children(
                items
                    .clone()
                    .filter(|i| !i.done)
                    .map(|i| self.inbox_row(i, p, cx)),
            )
            .when(completed > 0, |s| {
                s.child(
                    div()
                        .id("completed")
                        .cursor_pointer()
                        .py_3()
                        .text_color(p.muted)
                        .child(format!("{marker} Completed ({completed})"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_completed = !this.show_completed;
                            cx.notify()
                        })),
                )
            })
            .when(self.show_completed, |s| {
                s.children(items.filter(|i| i.done).map(|i| self.inbox_row(i, p, cx)))
            });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .items_center()
            .px_5()
            .child(
                div()
                    .w_full()
                    .max_w(px(720.))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .pt(if w.viewport_size().height > px(550.) {
                        px(40.)
                    } else {
                        px(12.)
                    })
                    .child(heading)
                    .child(capture)
                    .child(list)
                    .child(
                        div()
                            .py_3()
                            .text_xs()
                            .text_color(p.muted)
                            .child("Quick capture from any page   ⌘ ⇧ I"),
                    ),
            )
    }
}
