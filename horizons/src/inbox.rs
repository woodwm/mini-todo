use super::*;
impl Board {
    pub(super) fn inbox_count(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.lane == Horizon::Inbox && !i.done)
            .count()
    }

    pub(super) fn open_inbox(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.page = Page::Inbox;
        self.sync_capture(today_date(), w, cx);
        self.editors.panel = None;
        self.drafts.inline = None;
        self.capture.update(cx, |field, cx| field.focus(w, cx));
        cx.notify();
    }

    pub(super) fn view_today(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.periods[Horizon::Today as usize] = today_date();
        self.page = Page::Today;
        self.drafts.inline = None;
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn capture_item(&mut self, cx: &mut Context<Self>) {
        if self.busy() || self.editors.panel.is_some() {
            return;
        }
        let text = self.capture.read(cx).value();
        let title = match crate::application::document::task_title(&text) {
            Ok(title) => title.to_owned(),
            Err(message) => {
                self.error = Some(message.into());
                cx.notify();
                return;
            }
        };
        let place = match self.page {
            Page::Today => Placement::new(Horizon::Today, today_date()),
            Page::Project(_) | Page::Inbox => Placement::new(Horizon::Inbox, today_date()),
            page => match self.drafts.inline {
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
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(ui::field(&self.capture, false, p)),
            )
            .child(
                ui::secondary("capture", "Add", p)
                    .bg(p.wash)
                    .text_color(p.accent)
                    .font_weight(FontWeight::SEMIBOLD)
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
        if let Some((page, active)) = self.drafts.inline
            && page == self.page
            && active.lane == place.lane
            && active.lane.start(active.date) == place.lane.start(place.date)
        {
            return div()
                .debug_selector(|| "inline-input".into())
                .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, w, cx| {
                    if event.button != MouseButton::Left
                        || this.busy()
                        || this.selection.help
                        || this.menu_click(event)
                    {
                        return;
                    }
                    // Let controls such as Shortcuts request that focus stay in the input.
                    let board = cx.weak_entity();
                    w.defer(cx, move |w, cx| {
                        let _ = board.update(cx, |b, cx| {
                            if b.capture.read(cx).focus_handle(cx).is_focused(w) {
                                if w.default_prevented() {
                                    return;
                                }
                                b.focus.focus(w, cx);
                            }
                            b.drafts.inline = None;
                            cx.notify();
                        });
                    });
                }))
                .py_1()
                .child(ui::field(&self.capture, false, p))
                .into_any_element();
        }
        div()
            .id(("inline", key))
            .debug_selector(move || format!("inline-add-{:?}-{key}", place.lane))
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
                if this.busy() {
                    return;
                }
                if this.page.is_planner() {
                    this.selected = place.date;
                }
                this.drafts.inline = Some((this.page, place));
                this.capture.update(cx, |field, cx| field.focus(w, cx));
                cx.notify()
            }))
            .into_any_element()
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
                self.action("Expand Today ↗", p, cx, Self::view_today)
                    .text_color(p.accent),
            );
        let capture = self.capture_bar(p, cx);
        let marker = if self.show_completed { "▾" } else { "▸" };
        let list =
            div()
                .id("inbox-items")
                .flex_1()
                .min_h_0()
                .track_scroll(&self.selection.scroll)
                .overflow_y_scroll()
                .pb_4()
                .when(count == 0, |s| {
                    s.child(div().rounded_lg().bg(p.wash).p_4().mt_3()
                        .text_color(p.muted).child(
                    "Your inbox is clear. Type above or drop an email here to add a task.",
                ))
                })
                .children(
                    items
                        .clone()
                        .filter(|i| !i.done)
                        .map(|i| self.agenda_row(i, p, cx)),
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
                                this.selection.ids.clear();
                                this.show_completed = !this.show_completed;
                                cx.notify()
                            })),
                    )
                })
                .when(self.show_completed, |s| {
                    s.children(items.filter(|i| i.done).map(|i| self.agenda_row(i, p, cx)))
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
                    .max_w(px(740.))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .pt(if workspace_size(w).height > px(550.) {
                        px(24.)
                    } else {
                        px(12.)
                    })
                    .child(heading)
                    .child(
                        div()
                            .text_sm()
                            .text_color(p.muted)
                            .mb_4()
                            .child("Capture ideas here and decide when to work on them later."),
                    )
                    .child(capture)
                    .child(list)
                    .child(div().py_3().text_xs().text_color(p.muted).child(
                        if cfg!(target_os = "macos") {
                            "Add to Inbox from any view   ⌘⇧I"
                        } else {
                            "Add to Inbox from any view   Ctrl+Shift+I"
                        },
                    )),
            )
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn planning_from_inbox_keeps_one_task_and_protects_schedules() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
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
        extra_days: 0,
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
        assert!(matches!(b.editors.panel,Some(Panel::ConfirmMove(task,place)) if task==id && place.lane==Horizon::Inbox));
        assert_eq!(b.item(id).schedule,schedule);
        assert!(day.matches(b.item(id)));
    }).unwrap();
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn clicking_away_dismisses_inline_add_and_preserves_the_draft() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let items = db.load().unwrap();
    let count = items.len();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, vec![], true, w, cx));
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    draw(cx);
    let today = "inline-add-Today-0";
    let open = |add: &'static str, cx: &mut VisualTestContext| {
        let button = cx.debug_bounds(add).unwrap().center();
        cx.simulate_click(button, Modifiers::default());
        draw(cx);
        assert!(cx.debug_bounds("inline-input").is_some());
    };
    let dismiss = |cx: &mut VisualTestContext| {
        cx.simulate_click(point(px(2.), title_height() + px(2.)), Modifiers::default());
        draw(cx);
        assert!(cx.debug_bounds("inline-input").is_none());
    };
    open(today, cx);
    dismiss(cx);
    open(today, cx);
    let input = cx.debug_bounds("inline-input").unwrap().center();
    cx.simulate_click(input, Modifiers::default());
    cx.simulate_keystrokes("a b c");
    draw(cx);
    assert!(cx.debug_bounds("inline-input").is_some());
    dismiss(cx);
    open(today, cx);
    open("inline-add-Week-1", cx);
    cx.update(|w, cx| {
        let b = board.read(cx);
        assert_eq!(b.drafts.inline.unwrap().1.lane, Horizon::Week);
        assert!(b.capture.read(cx).value().is_empty());
        assert!(b.capture.read(cx).focus_handle(cx).is_focused(w));
    });
    open(today, cx);
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert_eq!(b.items.len(), count);
        assert_eq!(b.capture.read(cx).value().as_ref(), "abc");
    });
}
