use super::*;

impl Board {
    pub(super) fn date_options(
        &self,
        plan: &Plan,
        date: Option<NaiveDate>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let clear = plan.can_clear().then(|| {
            self.action("Clear date", p, cx, Self::clear_date)
                .track_focus(&plan.clear)
                .debug_selector(|| "clear-date".into())
                .text_detail()
                .text_color(p.accent)
        });
        // Day shares its line with the end date controls.
        let (beside_end, alone) = if plan.lane == Horizon::Today {
            (clear, None)
        } else {
            (None, clear)
        };
        // "Clear date" below stands in for a Backlog tab.
        let choices = Horizon::BOARD.into_iter().map(|lane| {
            let chosen = plan.lane == lane || plan.lane == Horizon::Inbox && lane == Horizon::Today;
            // No Tab stop: the arrows on the When row change the tab.
            ui::segment(("choice", lane as usize), calendar::name(lane), chosen, p)
                .role(Role::RadioButton)
                .aria_label(calendar::name(lane))
                .aria_toggled(if chosen {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .debug_selector(move || format!("tab-{}", calendar::name(lane)))
                .on_click(cx.listener(move |b, _, w, cx| {
                    // The tabs stay while the row is outside them.
                    let outside = b.when_row_outside(w);
                    if let Some(plan) = b.plan_mut() {
                        plan.set_lane(lane, w, cx);
                        if lane.undated() && !outside {
                            plan.section = None;
                        }
                        b.editors.picker = None;
                        b.error = None;
                        b.focus.focus(w, cx);
                        cx.notify()
                    }
                }))
        });
        // Half-typed text leaves the calendar on the last chosen day.
        let start = date.unwrap_or(plan.picked);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .py_1()
            .child(ui::segments(p).children(choices))
            // A task with no date gets the Day calendar with nothing picked.
            .when(plan.lane != Horizon::Lifetime, |s| {
                let shown = if plan.picking_end {
                    start + Duration::days(plan.extra_days.into())
                } else {
                    start
                };
                s.child(
                    self.picker((plan.lane != Horizon::Inbox).then_some(shown), p, cx)
                        .debug_selector(|| "schedule-calendar".to_string()),
                )
            })
            .when(plan.lane == Horizon::Today, |s| {
                let label = if plan.picking_end {
                    "Cancel"
                } else if plan.extra_days > 0 {
                    "Edit end date"
                } else {
                    "＋ Add end date"
                };
                s.child(
                    div()
                        .flex()
                        .items_center()
                        .when(plan.picking_end, |s| {
                            s.child(div().text_detail().child("Select the last day"))
                                .child(div().flex_1())
                        })
                        .child(
                            self.action(label, p, cx, |b, w, cx| {
                                if let Some(plan) = b.plan_mut() {
                                    let button = plan.end_day.clone();
                                    if plan.repeat != Repeat::Off
                                        || !plan.start.read(cx).value().trim().is_empty()
                                        || !plan.end.read(cx).value().trim().is_empty()
                                    {
                                        b.error = Some(
                                            "Clear the time and turn off repeat first.".into(),
                                        );
                                    } else {
                                        plan.picking_end = !plan.picking_end;
                                        b.editors.picker = None;
                                        b.error = None;
                                        b.focus.focus(w, cx);
                                    }
                                    if w.last_input_was_keyboard() {
                                        button.focus(w, cx);
                                    }
                                    cx.notify();
                                }
                            })
                            .track_focus(&plan.end_day)
                            .debug_selector(|| "choose-end-date".into())
                            .text_detail()
                            .text_color(p.accent),
                        )
                        .when(plan.extra_days > 0 && !plan.picking_end, |s| {
                            s.child(
                                self.action("Clear end", p, cx, |b, w, cx| {
                                    if let Some(plan) = b.plan_mut() {
                                        // This button goes, so keyboard focus moves beside it.
                                        if w.last_input_was_keyboard() {
                                            plan.end_day.focus(w, cx);
                                        }
                                        plan.extra_days = 0;
                                        plan.picking_end = false;
                                        plan.show_day(w, cx);
                                        b.editors.picker = None;
                                        b.error = None;
                                        cx.notify();
                                    }
                                })
                                .track_focus(&plan.clear_end)
                                .text_detail()
                                .text_color(p.muted),
                            )
                        })
                        .when_some(beside_end, |s, clear| s.child(div().flex_1()).child(clear)),
                )
            })
            .children(alone.map(|clear| div().flex().child(clear)))
    }

    /// Drafts the task as undated. Apply or Add saves it.
    pub(super) fn clear_date(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let outside = self.when_row_outside(w);
        if let Some(plan) = self.plan_mut() {
            plan.lane = Horizon::Inbox;
            // Drops typed text, which would otherwise outlive the date.
            plan.set_day(plan.picked, w, cx);
            if outside {
                // The calendar stays, and the next date can be typed at once.
                plan.date.update(cx, |field, cx| field.focus(w, cx));
            } else {
                plan.collapse();
                plan.rows[Section::Date as usize].focus(w, cx);
            }
            self.editors.picker = None;
            self.error = None;
            cx.notify();
        }
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn clear_date_is_a_draft_until_applied() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db.clone(), vec![], vec![], false, w, cx));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    let click = |id: &'static str, cx: &mut VisualTestContext| {
        let at = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("Missing {id}"))
            .center();
        cx.simulate_click(at, Modifiers::default());
        draw(cx);
    };
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.guide = false;
            b.open_task(
                None,
                Placement::new(Horizon::Today, today),
                Some((540, 600)),
                Some(point(px(20.), px(40.))),
                w,
                cx,
            );
            let Some(Panel::Task(task)) = b.editors.panel() else {
                panic!()
            };
            task.title
                .update(cx, |f, cx| f.set_value("Dated task", w, cx));
            b.save(cx);
        })
    });
    draw(cx);
    let id = db.load().unwrap()[0].id;
    let open = |cx: &mut VisualTestContext| {
        cx.update(|w, cx| {
            board.update(cx, |b, cx| b.open_when(id, point(px(20.), px(40.)), w, cx))
        });
        draw(cx);
    };

    open(cx);
    click("clear-date", cx);
    assert!(cx.debug_bounds("clear-date").is_none());
    assert_eq!(db.load().unwrap()[0].lane, Horizon::Today);
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert_eq!(db.load().unwrap()[0].schedule.block, Some((540, 600)));

    open(cx);
    click("clear-date", cx);
    cx.update(|_, cx| board.update(cx, |b, cx| b.save(cx)));
    draw(cx);
    let saved = db.load().unwrap();
    assert_eq!(saved[0].lane, Horizon::Inbox);
    assert_eq!(saved[0].schedule, Schedule::default());

    // With no date the Day calendar is already there, with nothing picked.
    open(cx);
    assert!(cx.debug_bounds("clear-date").is_none());
    assert!(cx.debug_bounds("schedule-calendar").is_some());

    // The row is typable from the start, and erasing the text leaves no date.
    let lane = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let Some(Panel::When(_, plan)) = board.read(cx).editors.panel() else {
                panic!()
            };
            plan.lane
        })
    };
    click("schedule-date", cx);
    cx.simulate_input("tomorrow");
    draw(cx);
    assert_eq!(lane(cx), Horizon::Today);
    cx.simulate_keystrokes("cmd-a backspace");
    draw(cx);
    assert_eq!(lane(cx), Horizon::Inbox);
    let cell: &'static str = Box::leak(format!("pick-{today}").into_boxed_str());
    click(cell, cx);
    cx.update(|_, cx| board.update(cx, |b, cx| b.save(cx)));
    draw(cx);
    let saved = db.load().unwrap();
    assert_eq!(saved[0].lane, Horizon::Today);
    assert_eq!(saved[0].period, Some(today));
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn typed_date_and_calendar_replace_each_other() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db.clone(), vec![], vec![], false, w, cx));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    let click = |id: &str, cx: &mut VisualTestContext| {
        let at = cx
            .debug_bounds(Box::leak(id.to_owned().into_boxed_str()))
            .unwrap_or_else(|| panic!("Missing {id}"))
            .center();
        cx.simulate_click(at, Modifiers::default());
        draw(cx);
    };
    let planned = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let Some(Panel::Task(task)) = board.read(cx).editors.panel() else {
                panic!()
            };
            (task.plan.day(cx), task.plan.date.read(cx).value())
        })
    };
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.guide = false;
            b.open_task(
                None,
                Placement::new(Horizon::Today, today),
                None,
                Some(point(px(20.), px(40.))),
                w,
                cx,
            );
            let Some(Panel::Task(task)) = b.editors.panel() else {
                panic!()
            };
            task.title
                .update(cx, |f, cx| f.set_value("Typed task", w, cx));
        })
    });
    draw(cx);
    click("schedule-When", cx);
    assert!(cx.debug_bounds("date-shortcut-Today").is_none());

    // The calendar stays in view while typing, and follows the text.
    cx.update(|_, cx| board.update(cx, |b, _| b.editors.picker = Some(today)));
    click("schedule-date", cx);
    cx.simulate_input("tomorro");
    draw(cx);
    assert_eq!(planned(cx).0, None);
    assert!(cx.debug_bounds("schedule-calendar").is_some());
    cx.simulate_input("w");
    draw(cx);
    assert_eq!(planned(cx).0, Some(today + Duration::days(1)));
    cx.update(|_, cx| assert_eq!(board.read(cx).editors.picker, None));

    // Picking a day replaces the typed text. The typed day is always on screen.
    let next = today + Duration::days(1);
    click(&format!("pick-{next}"), cx);
    assert_eq!(planned(cx), (Some(next), "".into()));

    // The field closed with the calendar, so it must hand the keyboard back.
    cx.update(|w, cx| {
        let Some(Panel::Task(task)) = board.read(cx).editors.panel() else {
            panic!()
        };
        assert!(!task.plan.date.focus_handle(cx).is_focused(w));
    });
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|_, cx| assert!(board.read(cx).editors.panel().is_none()));
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            let at = Some(point(px(20.), px(40.)));
            b.open_task(None, Placement::new(Horizon::Today, today), None, at, w, cx);
            let Some(Panel::Task(task)) = b.editors.panel() else {
                panic!()
            };
            task.title
                .update(cx, |f, cx| f.set_value("Typed task", w, cx));
        })
    });
    draw(cx);

    // Return in the field saves the typed date.
    click("schedule-When", cx);
    click("schedule-date", cx);
    cx.simulate_input("tomorrow");
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_eq!(
        db.load().unwrap()[0].period,
        Some(today + Duration::days(1))
    );
}
