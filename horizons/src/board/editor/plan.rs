use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Endpoint {
    Start,
    End,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Section {
    Date,
    Time,
    Repeat,
}

pub(in crate::board) struct Plan {
    pub(in crate::board) rows: [FocusHandle; 3],
    pub(in crate::board) submit: FocusHandle,
    pub(super) clear: FocusHandle,
    // The other buttons that Tab stops at.
    pub(in crate::board) arrows: [FocusHandle; 2],
    pub(super) end_day: FocusHandle,
    pub(super) clear_end: FocusHandle,
    pub(super) durations: [FocusHandle; 4],
    pub(super) clear_time: FocusHandle,
    pub(in crate::board) choose: FocusHandle,
    pub(in crate::board) cancel: FocusHandle,
    pub(super) section: Option<Section>,
    pub lane: Horizon,
    /// The day chosen so far. Text in `date` overrides it.
    pub(in crate::board) picked: NaiveDate,
    pub date: Entity<InputState>,
    /// Typing gave a task with no date its day, so erasing the text undoes it.
    dated_by_typing: bool,
    pub(in crate::board) extra_days: u32,
    pub(in crate::board) picking_end: bool,
    pub start: Entity<InputState>,
    pub end: Entity<InputState>,
    pub repeat: Repeat,
    pub(super) dropdown: Option<Endpoint>,
    pub(super) scroll: ScrollHandle,
}

impl Plan {
    pub(super) fn new(
        place: Placement,
        schedule: Schedule,
        w: &mut Window,
        cx: &mut Context<Board>,
    ) -> Self {
        let (start, end) = schedule
            .block
            .map(|(a, b)| (hours::clock(a), hours::clock(b)))
            .unwrap_or_default();
        let plan = Self {
            lane: place.lane,
            extra_days: schedule.extra_days,
            picking_end: false,
            picked: place.date,
            date: input(String::new(), "", w, cx),
            dated_by_typing: false,
            start: input(start, "Start", w, cx),
            end: input(end, "End", w, cx),
            repeat: schedule.repeat,
            rows: std::array::from_fn(|_| cx.focus_handle()),
            submit: cx.focus_handle(),
            clear: cx.focus_handle(),
            arrows: std::array::from_fn(|_| cx.focus_handle()),
            end_day: cx.focus_handle(),
            clear_end: cx.focus_handle(),
            durations: std::array::from_fn(|_| cx.focus_handle()),
            clear_time: cx.focus_handle(),
            choose: cx.focus_handle(),
            cancel: cx.focus_handle(),
            section: None,
            dropdown: None,
            scroll: ScrollHandle::new(),
        };
        plan.show_day(w, cx);
        plan
    }

    /// The empty date field reads as the chosen date, ready to type over.
    pub(in crate::board) fn show_day(&self, w: &mut Window, cx: &mut Context<Board>) {
        let label = match (self.lane, self.extra_days) {
            (Horizon::Inbox, _) => "No date".into(),
            (_, 0) => planning::when_label(Horizon::Today, Some(self.picked), today_date()),
            (_, days) => {
                planning::range_label(self.picked, self.picked + Duration::days(days.into()))
            }
        };
        self.date
            .update(cx, |f, cx| f.set_placeholder(label, w, cx));
    }

    /// The planned day, or `None` while the typed text is not a date.
    pub(in crate::board) fn day(&self, cx: &App) -> Option<NaiveDate> {
        let typed = self.date.read(cx).value();
        if typed.trim().is_empty() {
            Some(self.picked)
        } else {
            planning::parse_date(&typed, today_date())
        }
    }

    /// Chooses a day from the calendar or the keyboard, replacing typed text.
    pub(in crate::board) fn set_day(
        &mut self,
        day: NaiveDate,
        w: &mut Window,
        cx: &mut Context<Board>,
    ) {
        self.picked = day;
        self.dated_by_typing = false;
        self.date.update(cx, |f, cx| f.set_value("", w, cx));
        self.show_day(w, cx);
    }

    /// Only the Day tab shows the typed field, so leaving it settles the text.
    pub(super) fn set_lane(&mut self, lane: Horizon, w: &mut Window, cx: &mut Context<Board>) {
        let day = self.day(cx).unwrap_or(self.picked);
        self.lane = lane;
        self.set_day(day, w, cx);
        self.picking_end = false;
    }

    /// Keeps the rest of the draft in step with what is typed in the date field.
    pub(super) fn follow_typing(&mut self, cx: &App) {
        let erased = self.date.read(cx).value().trim().is_empty();
        if self.lane == Horizon::Inbox && !erased {
            self.lane = Horizon::Today;
            self.dated_by_typing = true;
        } else if self.dated_by_typing && erased {
            self.lane = Horizon::Inbox;
            self.dated_by_typing = false;
        }
        self.picking_end = false;
        // Typing shows the calendar that it moves.
        self.section = Some(Section::Date);
        self.dropdown = None;
    }

    /// Whether the plan has a day that can be typed, which a task with no date can be given.
    pub(in crate::board) fn typable(&self) -> bool {
        matches!(self.lane, Horizon::Today | Horizon::Inbox)
    }

    /// Whether the calendar, and in a form the date field, is showing.
    pub(in crate::board) fn date_open(&self) -> bool {
        self.section == Some(Section::Date)
    }

    /// The draft as the When row words it.
    pub(in crate::board) fn label(&self, cx: &App) -> String {
        match self.day(cx) {
            Some(start) if self.lane == Horizon::Today && self.extra_days > 0 => {
                planning::range_label(start, start + Duration::days(self.extra_days.into()))
            }
            date => planning::when_label(self.lane, date, today_date()),
        }
    }

    pub(in crate::board) fn read(&self, cx: &App) -> Result<(Placement, Schedule), &'static str> {
        let date = if self.lane.undated() {
            today_date()
        } else {
            self.day(cx)
                .ok_or("Enter a date or select one from the calendar.")?
        };
        let place = Placement::new(self.lane, date);
        let schedule = if self.lane == Horizon::Today {
            let start = self.start.read(cx).value();
            let end = self.end.read(cx).value();
            let block = if start.trim().is_empty() && end.trim().is_empty() {
                None
            } else {
                hours::parse_range(&format!("{start}-{end}")).map_err(
                    |_| "Enter a start and a later end on the same day, e.g. 09:00 to 10:30.",
                )?
            };
            Schedule::new(place, self.extra_days, block, self.repeat)?
        } else {
            Schedule::new(place, 0, None, Repeat::Off)?
        };
        Ok((place, schedule))
    }

    /// Whether the open date picker offers "Clear date".
    pub(super) fn can_clear(&self) -> bool {
        self.section == Some(Section::Date) && self.lane != Horizon::Inbox && !self.picking_end
    }

    pub(in crate::board) fn focus_date_row(&self, w: &mut Window, cx: &mut App) {
        self.rows[Section::Date as usize].focus(w, cx);
    }

    pub(in crate::board) fn collapse(&mut self) {
        self.section = None;
        self.dropdown = None;
        self.picking_end = false;
    }

    pub(super) fn reveal_invalid(&mut self, cx: &App) {
        self.collapse();
        if self.day(cx).is_none() || self.extra_days > 0 {
            self.section = Some(Section::Date);
        } else {
            self.open_time();
        }
    }

    pub(in crate::board) fn open_time(&mut self) {
        self.collapse();
        self.section = Some(Section::Time);
    }

    pub(super) fn show_times(&mut self, endpoint: Endpoint, cx: &App) {
        self.open_time();
        let start = hours::parse_clock(self.start.read(cx).value().trim()).unwrap_or(540);
        let selected = match endpoint {
            Endpoint::Start => start,
            Endpoint::End => hours::parse_clock(self.end.read(cx).value().trim()).unwrap_or(start),
        };
        self.dropdown = Some(endpoint);
        self.scroll.set_offset(point(
            px(0.),
            px(-TIME_ROW * (selected / 60).saturating_sub(1) as f32),
        ));
    }

    pub(super) fn set_block(
        &mut self,
        block: Option<(u16, u16)>,
        w: &mut Window,
        cx: &mut Context<Board>,
    ) {
        let (a, b) = block
            .map(|(a, b)| (hours::clock(a), hours::clock(b)))
            .unwrap_or_default();
        self.start.update(cx, |f, cx| f.set_value(a, w, cx));
        self.end.update(cx, |f, cx| f.set_value(b, w, cx));
        self.dropdown = None;
    }

    pub(super) fn select_time(
        &mut self,
        endpoint: Endpoint,
        minutes: u16,
        w: &mut Window,
        cx: &mut Context<Board>,
    ) {
        match endpoint {
            Endpoint::Start => {
                let duration = match (
                    hours::parse_clock(&self.start.read(cx).value()),
                    hours::parse_clock(&self.end.read(cx).value()),
                ) {
                    (Ok(a), Ok(b)) if b > a => b - a,
                    (Err(_), Ok(b)) if b > minutes => b - minutes,
                    _ => 60,
                };
                self.set_block(Some((minutes, (minutes + duration).min(1440))), w, cx)
            }
            Endpoint::End => {
                self.end
                    .update(cx, |f, cx| f.set_value(hours::clock(minutes), w, cx));
                self.dropdown = None;
            }
        }
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn time_lists_preserve_duration_and_end_at_midnight() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), vec![], vec![], false, w, cx));
    win.update(&mut app, |b, w, cx| {
        b.open_task(
            None,
            Placement::new(Horizon::Today, today),
            Some((540, 630)),
            Some(point(px(40.), px(40.))),
            w,
            cx,
        );
        let Some(Panel::Task(t)) = b.editors.panel() else {
            panic!()
        };
        t.title.update(cx, |f, cx| f.set_value("Late task", w, cx));
    })
    .unwrap();
    for endpoint in [Endpoint::Start, Endpoint::End] {
        win.update(&mut app, |b, _, _| {
            let plan = b.plan_mut().unwrap();
            plan.section = Some(Section::Time);
            plan.dropdown = Some(endpoint)
        })
        .unwrap();
        app.update_window(win.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
    }
    win.update(&mut app, |b, w, cx| {
        let plan = b.plan_mut().unwrap();
        plan.select_time(Endpoint::Start, 600, w, cx);
        assert_eq!(plan.read(cx).unwrap().1.block, Some((600, 690)));
        plan.select_time(Endpoint::End, 645, w, cx);
        assert_eq!(plan.read(cx).unwrap().1.block, Some((600, 645)));
        plan.repeat = Repeat::Daily;
        plan.set_block(None, w, cx);
        assert_eq!(plan.read(cx).unwrap().1.block, None);
        plan.select_time(Endpoint::Start, 1425, w, cx);
        assert_eq!(plan.read(cx).unwrap().1.block, Some((1425, 1440)));
        plan.lane = Horizon::Week;
        assert_eq!(plan.read(cx).unwrap().1, Schedule::default());
        plan.lane = Horizon::Today;
        b.save(cx);
    })
    .unwrap();
    app.run_until_parked();
    let saved = db.load().unwrap();
    assert_eq!(saved[0].schedule.block, Some((1425, 1440)));
    assert_eq!(saved[0].schedule.repeat, Repeat::Daily);
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn task_editor_applies_shared_schedule_checks() {
    let dir = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(dir.path(), false, today).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    win.update(&mut app, |_, w, cx| {
        let place = Placement::new(Horizon::Today, today);
        let mut plan = Plan::new(place, Schedule::default(), w, cx);
        plan.extra_days = 1;
        plan.repeat = Repeat::Daily;
        assert!(plan.read(cx).is_err());
        plan.repeat = Repeat::Off;
        assert_eq!(plan.read(cx).unwrap().1.extra_days, 1);
        plan.date
            .update(cx, |field, cx| field.set_value("9999-12-31", w, cx));
        assert!(plan.read(cx).is_err());
        plan.extra_days = 0;
        plan.date
            .update(cx, |field, cx| field.set_value("0000-01-01", w, cx));
        assert!(plan.read(cx).is_err());
    })
    .unwrap();
}
