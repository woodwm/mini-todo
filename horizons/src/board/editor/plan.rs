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
    pub(super) rows: [FocusHandle; 3],
    pub(in crate::board) submit: FocusHandle,
    pub(super) section: Option<Section>,
    pub(super) typing_date: bool,
    pub lane: Horizon,
    pub date: Entity<InputState>,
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
        Self {
            lane: place.lane,
            extra_days: schedule.extra_days,
            picking_end: false,
            date: input(place.date.to_string(), "YYYY-MM-DD", w, cx),
            start: input(start, "Start", w, cx),
            end: input(end, "End", w, cx),
            repeat: schedule.repeat,
            rows: std::array::from_fn(|_| cx.focus_handle()),
            submit: cx.focus_handle(),
            section: None,
            typing_date: false,
            dropdown: None,
            scroll: ScrollHandle::new(),
        }
    }

    pub(in crate::board) fn read(&self, cx: &App) -> Result<(Placement, Schedule), &'static str> {
        let date = if self.lane.undated() {
            today_date()
        } else {
            planning::parse_date(&self.date.read(cx).value(), today_date())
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

    pub(in crate::board) fn collapse(&mut self) {
        self.section = None;
        self.dropdown = None;
        self.typing_date = false;
        self.picking_end = false;
    }

    pub(super) fn reveal_invalid(&mut self, cx: &App) {
        self.collapse();
        if planning::parse_date(&self.date.read(cx).value(), today_date()).is_none() {
            self.section = Some(Section::Date);
            self.typing_date = self.lane == Horizon::Today;
        } else if self.extra_days > 0 {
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
        let Some(Panel::Task(t)) = &b.editors.panel else {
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
