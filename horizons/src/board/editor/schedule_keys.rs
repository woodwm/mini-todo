use super::time_picker::DURATIONS;
use super::*;

impl Board {
    pub(in crate::board) fn schedule_keys(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = e.keystroke.modifiers;
        if self.busy() || mods.platform || mods.control || mods.alt {
            return;
        }
        if let Some(Panel::Field(Field::Deadline(_), field)) = self.editors.panel() {
            let scope = field.focus_handle(cx);
            match e.keystroke.key.as_str() {
                "tab" if mods.shift => {
                    if scope.contains_focused(w, cx) {
                        w.focus_prev(cx);
                    }
                    if !scope.contains_focused(w, cx) || scope.is_focused(w) {
                        self.deadline_apply.focus(w, cx);
                    }
                }
                "tab" => {
                    if scope.contains_focused(w, cx) {
                        w.focus_next(cx);
                    }
                    if !scope.contains_focused(w, cx) {
                        scope.focus(w, cx);
                        w.focus_next(cx);
                    }
                }
                "enter"
                    if scope.is_focused(w)
                        || self.focus.is_focused(w)
                        || self.editors.focus.popover(cx).is_focused(w) =>
                {
                    self.save(cx)
                }
                _ => return,
            }
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        let outside = self.when_row_outside(w);
        let choose = matches!(self.editors.panel(),
            Some(Panel::Task(task)) if self.choose_instead(task, cx).is_some());
        let browsed = self.editors.picker;
        let title = match self.editors.panel() {
            Some(Panel::Task(task)) => Some(task.title.focus_handle(cx)),
            _ => None,
        };
        let Some(plan) = self.editors.plan_mut() else {
            return;
        };
        let row = [Section::Date, Section::Time, Section::Repeat]
            .into_iter()
            .find(|s| plan.rows[*s as usize].is_focused(w));
        let key = e.keystroke.key.as_str();
        match key {
            "tab" => {
                let mut stops: Vec<_> = title.into_iter().collect();
                stops.push(plan.rows[Section::Date as usize].clone());
                if plan.typable() && (outside || plan.section == Some(Section::Date)) {
                    stops.push(plan.date.focus_handle(cx));
                }
                // The rest follows the order of `date_options` and `time_editor`,
                // without what is hidden or disabled.
                if plan.section == Some(Section::Date) {
                    if plan.lane != Horizon::Lifetime {
                        let step = match plan.lane {
                            Horizon::Month => 12,
                            Horizon::Year => 120,
                            _ => 1,
                        };
                        // The month that `picker` shows.
                        let shown = browsed.unwrap_or_else(|| {
                            let day = plan.day(cx).unwrap_or(plan.picked);
                            match plan.lane {
                                Horizon::Inbox => today_date(),
                                _ if plan.picking_end => {
                                    day + Duration::days(plan.extra_days.into())
                                }
                                _ => day,
                            }
                        });
                        for (arrow, delta) in plan.arrows.iter().zip([-step, step]) {
                            let month = calendar::shift(shown, Horizon::Month, delta);
                            if (1..=9999).contains(&month.year()) {
                                stops.push(arrow.clone());
                            }
                        }
                    }
                    if plan.lane == Horizon::Today {
                        stops.push(plan.end_day.clone());
                        if plan.extra_days > 0 && !plan.picking_end {
                            stops.push(plan.clear_end.clone());
                        }
                    }
                }
                if plan.can_clear() {
                    stops.push(plan.clear.clone());
                }
                if plan.lane == Horizon::Today && plan.extra_days == 0 {
                    stops.push(plan.rows[Section::Time as usize].clone());
                    if plan.section == Some(Section::Time) {
                        stops.extend([plan.start.focus_handle(cx), plan.end.focus_handle(cx)]);
                        let start = plan.start.read(cx).value();
                        if !start.is_empty() || !plan.end.read(cx).value().is_empty() {
                            if let Ok(start) = hours::parse_clock(start.trim())
                                && start < 1440
                            {
                                for (handle, (_, _, length)) in plan.durations.iter().zip(DURATIONS)
                                {
                                    if start + length <= 1440 {
                                        stops.push(handle.clone());
                                    }
                                }
                            }
                            stops.push(plan.clear_time.clone());
                        }
                    }
                    stops.push(plan.rows[Section::Repeat as usize].clone());
                }
                if choose {
                    stops.push(plan.choose.clone());
                }
                stops.extend([plan.cancel.clone(), plan.submit.clone()]);
                let n = stops.len();
                let index = stops.iter().position(|f| f.is_focused(w));
                let next = if mods.shift {
                    (index.unwrap_or(0) + n - 1) % n
                } else {
                    index.map_or(0, |i| (i + 1) % n)
                };
                let target = &stops[next];
                if *target == plan.start.focus_handle(cx) {
                    plan.show_times(Endpoint::Start, cx);
                } else if *target == plan.end.focus_handle(cx) {
                    plan.show_times(Endpoint::End, cx);
                }
                target.focus(w, cx);
            }
            "enter" | "space" if plan.submit.is_focused(w) => self.save(cx),
            "enter" | "space" if plan.clear.is_focused(w) => self.clear_date(w, cx),
            "enter" | "space" if outside && row == Some(Section::Date) => self.edit_when(w, cx),
            "enter" | "space" => {
                let Some(section) = row else { return };
                self.toggle_section(section, w, cx);
            }
            "up" | "down"
                if row == Some(Section::Date)
                    && (outside || row == plan.section)
                    && plan.lane == Horizon::Inbox =>
            {
                // The first press chooses today, and later ones move from there.
                plan.lane = Horizon::Today;
                plan.set_day(today_date(), w, cx);
                self.editors.picker = None;
            }
            "up" | "down"
                if row == Some(Section::Date)
                    && (outside || row == plan.section)
                    && !plan.lane.undated() =>
            {
                let date = plan.day(cx).unwrap_or(plan.picked);
                let next = calendar::shift(date, plan.lane, if key == "up" { -1 } else { 1 });
                if (1..=9999).contains(&next.year()) {
                    plan.set_day(next, w, cx);
                    self.editors.picker = None;
                }
            }
            "left" | "right"
                if row.is_some()
                    && (row == plan.section || outside && row == Some(Section::Date)) =>
            {
                if row == Some(Section::Date) && row != plan.section {
                    plan.collapse();
                    plan.section = row;
                }
                let step = if key == "left" { -1 } else { 1 };
                match row {
                    Some(Section::Date) => {
                        let n = Horizon::BOARD.len() as isize;
                        // Without a date the Day tab is the one marked.
                        let from = match plan.lane {
                            Horizon::Inbox => Horizon::Today as isize,
                            lane => lane as isize,
                        };
                        let lane = Horizon::BOARD[(from + step).rem_euclid(n) as usize];
                        plan.set_lane(lane, w, cx);
                        self.editors.picker = None;
                    }
                    Some(Section::Repeat) => {
                        let i =
                            (plan.repeat as isize + step).rem_euclid(Repeat::ALL.len() as isize);
                        plan.repeat = Repeat::ALL[i as usize];
                    }
                    _ => return,
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        w.prevent_default();
        cx.notify();
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn new_task_keyboard_skips_hidden_schedule_controls() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db.clone(), vec![], vec![], false, w, cx));
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.guide = false;
            b.add_at(
                Placement::new(Horizon::Today, today_date()),
                point(px(20.), px(40.)),
                w,
                cx,
            );
        })
    });
    let keys = |cx: &mut VisualTestContext, sequence: &str| {
        for key in sequence.split_whitespace() {
            cx.simulate_keystrokes(key);
            cx.update(|w, cx| w.draw(cx).clear(cx));
        }
    };
    cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.simulate_input("Keyboard task");
    keys(cx, "tab enter");
    assert!(cx.debug_bounds("schedule-calendar").is_some());
    let planned = |cx: &mut VisualTestContext| {
        cx.update(|w, cx| {
            let Some(Panel::Task(task)) = board.read(cx).editors.panel() else {
                panic!()
            };
            (task.plan.lane, task.plan.submit.is_focused(w))
        })
    };
    // Left from Day wraps to Lifetime: the picker has no Backlog tab.
    keys(cx, "left");
    assert!(cx.debug_bounds("schedule-calendar").is_none());
    assert!(cx.debug_bounds("schedule-Time").is_none());
    keys(cx, "tab tab tab");
    assert_eq!(planned(cx), (Horizon::Lifetime, true));
    keys(cx, "shift-tab shift-tab enter");
    assert_eq!(planned(cx).0, Horizon::Inbox);
    assert!(cx.debug_bounds("clear-date").is_none());
    keys(cx, "tab tab");
    assert_eq!(planned(cx), (Horizon::Inbox, true));
    // With no date, the first Down chooses today and the next moves a day on.
    keys(cx, "shift-tab shift-tab enter down down tab");
    cx.update(|w, cx| {
        let Some(Panel::Task(task)) = board.read(cx).editors.panel() else {
            panic!()
        };
        assert!(task.plan.date.focus_handle(cx).is_focused(w));
    });
    // Past both arrows, the end date and Clear date.
    keys(cx, "tab tab tab tab tab space tab");
    cx.simulate_input("09:00");
    keys(cx, "tab");
    cx.simulate_input("10:00");
    // Past the four lengths and Clear time, and later Cancel.
    keys(cx, "tab tab tab tab tab tab enter right tab tab enter");
    cx.run_until_parked();
    let items = db.load().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].period, Some(today_date() + Duration::days(1)));
    assert_eq!(items[0].schedule.block, Some((540, 600)));
    assert_eq!(items[0].schedule.repeat, Repeat::Daily);
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn schedule_buttons_are_tab_stops_that_work_from_the_keyboard() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
    // Something waiting, so that the form offers the Backlog.
    db.commit(Change::Create {
        title: "Undated".into(),
        place: Placement::new(Horizon::Inbox, today),
        parent: None,
        schedule: Schedule::default(),
        project: None,
    })
    .unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), db.load().unwrap(), vec![], false, w, cx);
        b.guide = false;
        b
    });
    let add = |cx: &mut VisualTestContext| {
        cx.update(|w, cx| {
            board.update(cx, |b, cx| {
                let place = Placement::new(Horizon::Today, today);
                b.add_at(place, point(px(20.), px(40.)), w, cx);
            })
        });
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    // A button clicks on release, which `simulate_keystrokes` does not send.
    let press = |cx: &mut VisualTestContext, key: &'static str| {
        cx.simulate_keystrokes(key);
        cx.update(|w, cx| {
            w.dispatch_event(
                PlatformInput::KeyUp(KeyUpEvent {
                    keystroke: Keystroke::parse(key).unwrap(),
                }),
                cx,
            );
        });
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    let focused = |cx: &mut VisualTestContext| {
        cx.update(|w, cx| {
            let Some(Panel::Task(task)) = board.read(cx).editors.panel() else {
                panic!()
            };
            let plan = &task.plan;
            [
                ("title", task.title.focus_handle(cx)),
                ("when", plan.rows[0].clone()),
                ("time", plan.rows[1].clone()),
                ("repeat", plan.rows[2].clone()),
                ("date", plan.date.focus_handle(cx)),
                ("previous", plan.arrows[0].clone()),
                ("next", plan.arrows[1].clone()),
                ("end day", plan.end_day.clone()),
                ("clear end", plan.clear_end.clone()),
                ("clear date", plan.clear.clone()),
                ("start", plan.start.focus_handle(cx)),
                ("end", plan.end.focus_handle(cx)),
                ("15m", plan.durations[0].clone()),
                ("30m", plan.durations[1].clone()),
                ("1h", plan.durations[2].clone()),
                ("2h", plan.durations[3].clone()),
                ("clear time", plan.clear_time.clone()),
                ("choose", plan.choose.clone()),
                ("cancel", plan.cancel.clone()),
                ("save", plan.submit.clone()),
            ]
            .into_iter()
            .find(|(_, handle)| handle.is_focused(w))
            .map_or("nothing", |(name, _)| name)
        })
    };
    let walk = |cx: &mut VisualTestContext, names: &[&str]| {
        for name in names {
            press(cx, "tab");
            assert_eq!(focused(cx), *name);
        }
    };
    let tab_to = |cx: &mut VisualTestContext, name: &str| {
        for _ in 0..20 {
            if focused(cx) == name {
                return;
            }
            press(cx, "tab");
        }
        panic!("no stop named {name}");
    };
    let plan = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let b = board.read(cx);
            let Some(Panel::Task(task)) = b.editors.panel() else {
                panic!()
            };
            let end = task.plan.end.read(cx).value().to_string();
            (task.plan.lane, task.plan.picking_end, end, b.editors.picker)
        })
    };

    add(cx);
    tab_to(cx, "when");
    press(cx, "enter");
    walk(
        cx,
        &[
            "date",
            "previous",
            "next",
            "end day",
            "clear date",
            "time",
            "repeat",
            "choose",
            "cancel",
            "save",
            "title",
        ],
    );

    tab_to(cx, "next");
    press(cx, "enter");
    assert!(plan(cx).3.is_some_and(|month| month > today));
    assert_eq!(focused(cx), "next");
    press(cx, "shift-tab");
    press(cx, "space");
    assert_eq!(
        plan(cx).3.map(|month| (month.year(), month.month())),
        Some((today.year(), today.month()))
    );
    assert_eq!(focused(cx), "previous");

    tab_to(cx, "end day");
    press(cx, "enter");
    assert!(plan(cx).1);
    assert_eq!(focused(cx), "end day");
    press(cx, "space");
    assert!(!plan(cx).1);

    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            let plan = b.plan_mut().unwrap();
            plan.extra_days = 1;
            plan.show_day(w, cx);
            cx.notify();
        })
    });
    cx.update(|w, cx| w.draw(cx).clear(cx));
    tab_to(cx, "clear end");
    press(cx, "enter");
    assert_eq!(focused(cx), "end day");

    tab_to(cx, "time");
    press(cx, "enter");
    walk(cx, &["start"]);
    cx.simulate_input("09:00");
    walk(
        cx,
        &["end", "15m", "30m", "1h", "2h", "clear time", "repeat"],
    );
    tab_to(cx, "1h");
    press(cx, "enter");
    assert_eq!(plan(cx).2, "10:00");
    assert_eq!(focused(cx), "1h");
    tab_to(cx, "clear time");
    press(cx, "space");
    assert_eq!(plan(cx).2, "");
    assert_eq!(focused(cx), "time");

    tab_to(cx, "when");
    press(cx, "enter");
    tab_to(cx, "clear date");
    press(cx, "space");
    assert_eq!(plan(cx).0, Horizon::Inbox);
    assert_eq!(focused(cx), "when");

    tab_to(cx, "cancel");
    press(cx, "enter");
    cx.update(|_, cx| assert!(board.read(cx).editors.panel().is_none()));

    add(cx);
    tab_to(cx, "choose");
    press(cx, "enter");
    cx.update(|_, cx| {
        assert!(matches!(
            board.read(cx).editors.panel(),
            Some(Panel::Choose(_))
        ));
    });
}
