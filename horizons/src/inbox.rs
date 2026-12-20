use super::*;
impl Board {
    pub(super) fn inbox_count(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.lane == Horizon::Inbox && !i.done)
            .count()
    }

    pub(super) fn open_inbox(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.page = Page::Inbox;
        self.panel = None;
        self.inline = None;
        self.capture.update(cx, |field, cx| field.focus(w, cx));
        cx.notify();
    }

    fn view_today(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.periods[Horizon::Today as usize] = today_date();
        self.page = Page::Today;
        self.inline = None;
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn capture_item(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.panel.is_some() {
            return;
        }
        let title = self.capture.read(cx).value().trim().to_owned();
        if title.is_empty() {
            return;
        }
        let place = match self.page {
            Page::Today => Placement::new(Horizon::Today, today_date()),
            Page::Project(_) | Page::Inbox => Placement::new(Horizon::Inbox, today_date()),
            page => match self.inline {
                Some((active, place)) if active == page => place,
                _ => return,
            },
        };
        self.create_task(title, place, None, Schedule::default(), cx)
    }

    pub(super) fn capture_bar(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        div()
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
            )
    }

    pub(super) fn inline_add(
        &self,
        place: Placement,
        key: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some((page, active)) = self.inline
            && page == self.page
            && active.lane == place.lane
            && active.lane.start(active.date) == place.lane.start(place.date)
        {
            return div()
                .py_1()
                .child(Input::new(&self.capture))
                .into_any_element();
        }
        div()
            .id(("inline", key))
            .cursor_pointer()
            .rounded_md()
            .p_2()
            .text_color(p.muted)
            .hover(move |s| s.bg(p.wash).text_color(p.accent))
            .child(
                if self.page == Page::Horizons
                    && place.lane == Horizon::Today
                    && place.date == today_date()
                {
                    "＋ Add for today"
                } else {
                    "＋ Add"
                },
            )
            .on_click(cx.listener(move |this, _, w, cx| {
                if this.busy {
                    return;
                }
                if this.page.is_planner() {
                    this.selected = place.date;
                }
                this.inline = Some((this.page, place));
                this.capture.update(cx, |field, cx| field.focus(w, cx));
                cx.notify()
            }))
            .into_any_element()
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
                        .child("Move to Today")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.move_task(id, Placement::new(Horizon::Today, today_date()), cx)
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
                    .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                        this.open(Panel::Schedule(id), e.position(), cx)
                    })),
            )
    }
    pub(super) fn inbox_page(
        &self,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let count = self.inbox_count();
        let items = self.items.iter().rev().filter(|i| i.lane == Horizon::Inbox);
        let completed = items.clone().filter(|i| i.done).count();
        let heading = div()
            .flex()
            .items_center()
            .justify_between()
            .mb_1()
            .child(
                div()
                    .font_family("Georgia")
                    .text_size(px(28.))
                    .line_height(px(36.))
                    .child("Unplanned tasks"),
            )
            .child(
                self.action("View Today →", p, cx, Self::view_today)
                    .text_color(p.accent),
            );
        let capture = self.capture_bar(p, cx);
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
                        .child("Type a task above or drop an email here to save it for later."),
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
            .id("email-inbox")
            .email_drop(Destination::Inbox, p, cx)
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
                    .child(
                        div()
                            .text_sm()
                            .text_color(p.muted)
                            .mb_4()
                            .child("Keep tasks here until you decide when to work on them."),
                    )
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

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn planning_from_inbox_keeps_one_task_and_protects_schedules() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Arc::new(store::open(root.path(), false, today).unwrap());
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), vec![], vec![], false, w, cx));
    win.update(&mut app, |b, w, cx| {
        b.periods[Horizon::Today as usize] = today + Duration::days(2);
        b.open_inbox(w, cx);
        b.capture
            .update(cx, |f, cx| f.set_value("Review notes", w, cx));
        b.capture_item(cx);
    })
    .unwrap();
    app.run_until_parked();
    let day = Placement::new(Horizon::Today, today);
    let inbox = Placement::new(Horizon::Inbox, today);
    let id = win
        .update(&mut app, |b, _, cx| {
            assert_eq!(b.inbox_count(), 1);
            assert!(inbox.matches(&b.items[0]));
            let id = b.items[0].id;
            b.move_task(id, day, cx);
            id
        })
        .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, w, cx| {
        assert_eq!(b.inbox_count(), 0);
        assert_eq!(b.items.len(), 1);
        assert!(day.matches(b.item(id)));
        b.view_today(w, cx);
        assert!(b.page == Page::Today);
        assert_eq!(b.periods[Horizon::Today as usize], today);
        b.move_task(id, inbox, cx);
    })
    .unwrap();
    app.run_until_parked();
    let schedule = Schedule {
        block: Some((540, 600)),
        repeat: Repeat::Weekly,
        anchor: None,
    };
    win.update(&mut app, |b, _, cx| {
        assert_eq!(b.inbox_count(), 1);
        assert!(inbox.matches(b.item(id)));
        b.write(b.item(id).edit("Review notes".into(), day, schedule), cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app,|b,_,cx|{
        b.move_task(id,inbox,cx);
        assert!(matches!(b.panel,Some(Panel::ConfirmMove(task,place)) if task==id && place.lane==Horizon::Inbox));
        assert_eq!(b.item(id).schedule,schedule);
        assert!(day.matches(b.item(id)));
    }).unwrap();
}
