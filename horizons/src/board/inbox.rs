use super::*;
impl Board {
    pub(super) fn open_inbox(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.page = Page::Inbox;
        self.sync_capture(w, cx);
        self.editors.close_panel();
        self.drafts.inline = None;
        self.capture.update(cx, |field, cx| field.focus(w, cx));
        cx.notify();
    }

    pub(super) fn view_today(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        if !self.flush_before(cx, Self::view_today) {
            return;
        }
        self.periods[Horizon::Today as usize] = today_date();
        self.drafts.inline = None;
        self.open_planner(Page::Day, today_date(), w, cx);
    }

    pub(super) fn capture_item(&mut self, cx: &mut Context<Self>) {
        if self.busy() || self.editors.panel().is_some() {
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
            .child(div().flex_1().min_w_0().child(ui::named_field(
                &self.capture,
                "Task title",
                false,
                p,
            )))
            .child(
                ui::secondary("capture", "Add", p)
                    .bg(p.wash)
                    .text_color(p.accent)
                    .font_weight(FontWeight::SEMIBOLD)
                    // Where focus goes when a board's List is emptied.
                    .when(matches!(self.page, Page::Project(_)), |s| {
                        s.track_focus(&self.row_handle(focus::PAGE, focus::ADD, cx))
                    })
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
                .child(ui::named_field(&self.capture, "Task title", false, p))
                // Inside this element, so choosing does not count as clicking away.
                .when_some(self.choose_under(place), |s, date| {
                    s.child(div().flex().child(self.choose_link(
                        date,
                        "Choose from Backlog".into(),
                        None,
                        p,
                        cx,
                    )))
                })
                .into_any_element();
        }
        self.inline_button(place, key, false, p, cx)
    }

    pub(super) fn inline_button(
        &self,
        place: Placement,
        key: usize,
        icon_only: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let planner = self.page.is_planner();
        let today = today_date();
        // A column can be moved into the past, so name the period it adds to.
        let ended =
            self.page == Page::Horizons && place.lane.start(place.date) < place.lane.start(today);
        let label = if ended {
            let period = planning::when_label(place.lane, Some(place.date), today);
            format!("Add to {period}")
        } else if self.page == Page::Year {
            format!("Add goal for {}", place.date.format("%B %Y"))
        } else if self.page == Page::Month {
            format!("Add goal for week {}", place.date.iso_week().week())
        } else if planner {
            format!("Add to {}", planning::day_label(place.date, today_date()))
        } else {
            format!("Add to {}", calendar::name(place.lane))
        };
        let text = match (icon_only, ended) {
            (true, _) => "＋".to_owned(),
            (false, true) => format!("＋ {label}"),
            (false, false) => "＋ Add".to_owned(),
        };
        div()
            .id(("inline", key))
            .role(Role::Button)
            .map(|el| ui::keyboard_control(el, p))
            .when(self.page == Page::Horizons, |s| {
                s.track_focus(&self.row_handle(place.lane as i64, focus::ADD, cx))
            })
            .aria_label(label.clone())
            .when(icon_only, |s| s.tooltip(planning::hint(label)))
            .debug_selector(move || format!("inline-add-{:?}-{key}", place.lane))
            .cursor_pointer()
            .rounded_md()
            .p_2()
            .text_color(p.muted)
            .hover(move |s| s.bg(p.wash).text_color(p.accent))
            .when(planner, |s| s.text_body().text_color(p.muted.opacity(0.93)))
            .child(text)
            .when(ended, |s| {
                s.child(div().debug_selector(move || format!("inline-add-ended-{:?}", place.lane)))
            })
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
            assert_eq!(b.backlog_count(), 1);
            assert!(inbox.matches(&b.planner.items()[0]));
            let id = b.planner.items()[0].id;
            b.move_task(id, day, cx);
            id
        })
        .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, w, cx| {
        assert_eq!(b.backlog_count(), 0);
        assert_eq!(b.planner.items().len(), 1);
        assert!(day.matches(b.item(id)));
        b.view_today(w, cx);
        assert!(b.page == Page::Day && b.selected == today);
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
        assert_eq!(b.backlog_count(), 1);
        assert!(inbox.matches(b.item(id)));
        b.write(b.item(id).edit("Review notes".into(), day, schedule), cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app,|b,_,cx|{
        b.move_task(id,inbox,cx);
        assert!(matches!(b.editors.panel(),Some(Panel::ConfirmMove(task,place)) if *task==id && place.lane==Horizon::Inbox));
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
        cx.simulate_click(point(px(2.), TITLE_ROW + px(2.)), Modifiers::default());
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
        assert_eq!(b.planner.items().len(), count);
        assert_eq!(b.capture.read(cx).value().as_ref(), "abc");
    });
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
#[ignore = "manual headless GPUI draw timings on synthetic profiles"]
fn measure_list_draws() {
    for count in [100, 1000, 10000] {
        let dir = tempfile::tempdir().unwrap();
        let db = Workspace::open(dir.path(), false, "2028-02-29".parse().unwrap()).unwrap();
        db.seed_context_tasks(count).unwrap();
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (board, cx) = app.add_window_view(|w, cx| {
            let mut b = Board::new(db.clone(), db.load().unwrap(), vec![], false, w, cx);
            b.guide = false;
            b.page = Page::Inbox;
            b
        });
        cx.simulate_resize(size(px(1180.), px(680.)));
        for page in [Page::Inbox, Page::Completed] {
            cx.update(|_, cx| {
                board.update(cx, |b, cx| {
                    b.page = page;
                    for item in b.planner.items_mut() {
                        item.done = page == Page::Completed;
                    }
                    cx.notify();
                })
            });
            cx.run_until_parked();
            let mut samples = Vec::new();
            let mut max_rows = 0;
            for _ in 0..31 {
                selection::DRAWN.take();
                let start = std::time::Instant::now();
                cx.update(|w, cx| {
                    board.update(cx, |_, cx| cx.notify());
                    w.draw(cx).clear(cx);
                });
                samples.push(start.elapsed().as_micros());
                max_rows = max_rows.max(selection::DRAWN.take());
            }
            eprintln!("max rows per draw={max_rows}");
            let times = &mut samples[1..];
            times.sort_unstable();
            eprintln!(
                "{} {count} median={} p95={} us {times:?}",
                page.title(),
                (times[14] + times[15]) / 2,
                times[28]
            );
        }
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn backlog_keyboard_actions_and_inline_drafts_follow_the_destination() {
    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
    fn activate(cx: &mut VisualTestContext, key: &'static str) {
        cx.simulate_keystrokes(key);
        cx.update(|w, cx| {
            w.dispatch_event(
                PlatformInput::KeyUp(KeyUpEvent {
                    keystroke: Keystroke::parse(key).unwrap(),
                }),
                cx,
            );
        });
        draw(cx);
    }
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
    let create = |lane, date| {
        db.commit(Change::Create {
            title: format!("{lane:?} {date}"),
            place: Placement::new(lane, date),
            parent: None,
            project: None,
            schedule: Schedule::default(),
        })
        .unwrap()
        .created
        .unwrap()
    };
    let inbox = create(Horizon::Inbox, today);
    let goal = create(Horizon::Week, today);
    let overdue = create(Horizon::Today, today - Duration::days(1));
    for lane in [Horizon::Inbox, Horizon::Today] {
        db.commit(Change::Complete(create(lane, today), true))
            .unwrap();
    }
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), db.load().unwrap(), vec![], false, w, cx);
        b.guide = false;
        b.page = Page::Inbox;
        b
    });
    cx.simulate_resize(size(px(760.), px(680.)));
    draw(cx);
    // With the completed list closed, its toggle immediately precedes the footer.
    cx.update(|w, cx| board.read(cx).focus.clone().focus(w, cx));
    draw(cx);
    for _ in 0..2 {
        cx.simulate_keystrokes("shift-tab");
        draw(cx);
    }
    activate(cx, "space");
    cx.update(|_, cx| assert!(board.read(cx).show_completed));
    activate(cx, "enter");
    cx.update(|_, cx| assert!(!board.read(cx).show_completed));
    // A current goal has a plan, so only the two waiting tasks are listed.
    cx.update(|_, cx| {
        let ids = board.read(cx).list_ids();
        assert_eq!(ids, [overdue, inbox]);
        assert!(!ids.contains(&goal));
    });
    // Work from the last row upwards as each move removes its row.
    for (id, destination, stops) in [
        // Footer, Completed and When come before Tomorrow, then Today.
        (inbox, Placement::new(Horizon::Today, today), 5),
        (
            overdue,
            Placement::new(Horizon::Today, today + Duration::days(1)),
            4,
        ),
    ] {
        // The notice from the last move would add two more stops.
        cx.update(|w, cx| {
            board.update(cx, |b, cx| {
                b.move_notice = None;
                cx.notify()
            });
            board.read(cx).focus.clone().focus(w, cx)
        });
        draw(cx);
        for _ in 0..stops {
            cx.simulate_keystrokes("shift-tab");
            draw(cx);
        }
        activate(cx, "enter");
        cx.update(|_, cx| assert!(destination.matches(board.read(cx).item(id)), "{id}"));
    }
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.open_inbox(w, cx);
            b.capture
                .update(cx, |f, cx| f.set_value("Unplanned", w, cx));
            b.navigate_to(Page::Horizons, w, cx);
            b.drafts.inline = Some((b.page, Placement::new(Horizon::Today, today)));
            b.sync_capture(w, cx);
            assert!(b.capture.read(cx).value().is_empty());
            b.capture
                .update(cx, |f, cx| f.set_value("Today draft", w, cx));
            b.open_inbox(w, cx);
            assert_eq!(b.capture.read(cx).value().as_ref(), "Unplanned");
            b.navigate_to(Page::Horizons, w, cx);
            b.drafts.inline = Some((b.page, Placement::new(Horizon::Today, today)));
            b.sync_capture(w, cx);
            assert_eq!(b.capture.read(cx).value().as_ref(), "Today draft");
        })
    });
}
