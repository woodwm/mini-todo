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
        if let Some(Panel::Field(Field::Deadline(_), field)) = &self.editors.panel {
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
        let (plan, title) = match &mut self.editors.panel {
            Some(Panel::Task(task)) => (&mut task.plan, Some(task.title.focus_handle(cx))),
            Some(Panel::When(_, plan)) => (plan, None),
            _ => return,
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
                if plan.can_clear() {
                    stops.push(plan.clear.clone());
                }
                if plan.lane == Horizon::Today && plan.extra_days == 0 {
                    stops.push(plan.rows[Section::Time as usize].clone());
                    if plan.section == Some(Section::Time) {
                        stops.extend([plan.start.focus_handle(cx), plan.end.focus_handle(cx)]);
                    }
                    stops.push(plan.rows[Section::Repeat as usize].clone());
                }
                stops.push(plan.submit.clone());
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
            let Some(Panel::Task(task)) = &board.read(cx).editors.panel else {
                panic!()
            };
            (task.plan.lane, task.plan.submit.is_focused(w))
        })
    };
    // Left from Day wraps to Lifetime: the picker has no Backlog tab.
    keys(cx, "left");
    assert!(cx.debug_bounds("schedule-calendar").is_none());
    assert!(cx.debug_bounds("schedule-Time").is_none());
    keys(cx, "tab tab");
    assert_eq!(planned(cx), (Horizon::Lifetime, true));
    keys(cx, "shift-tab enter");
    assert_eq!(planned(cx).0, Horizon::Inbox);
    assert!(cx.debug_bounds("clear-date").is_none());
    keys(cx, "tab");
    assert_eq!(planned(cx), (Horizon::Inbox, true));
    // With no date, the first Down chooses today and the next moves a day on.
    keys(cx, "shift-tab enter down down tab");
    cx.update(|w, cx| {
        let Some(Panel::Task(task)) = &board.read(cx).editors.panel else {
            panic!()
        };
        assert!(task.plan.date.focus_handle(cx).is_focused(w));
    });
    keys(cx, "tab tab space tab");
    cx.simulate_input("09:00");
    keys(cx, "tab");
    cx.simulate_input("10:00");
    keys(cx, "tab enter right tab enter");
    cx.run_until_parked();
    let items = db.load().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].period, Some(today_date() + Duration::days(1)));
    assert_eq!(items[0].schedule.block, Some((540, 600)));
    assert_eq!(items[0].schedule.repeat, Repeat::Daily);
}
