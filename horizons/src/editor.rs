use super::*;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};

#[derive(Clone, Copy)]
pub(super) enum Field {
    BoardName(i64),
    ColumnName(i64, Option<i64>),
    Deadline(i64),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Endpoint {
    Start,
    End,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Section {
    Date,
    Time,
    Repeat,
}

pub(super) struct Plan {
    rows: [FocusHandle; 3],
    pub(super) submit: FocusHandle,
    section: Option<Section>,
    typing_date: bool,
    pub lane: Horizon,
    pub date: Entity<InputState>,
    pub(super) extra_days: u32,
    pub(super) picking_end: bool,
    pub start: Entity<InputState>,
    pub end: Entity<InputState>,
    pub repeat: Repeat,
    dropdown: Option<Endpoint>,
    scroll: ScrollHandle,
}

pub(super) struct TaskEditor {
    pub(super) from_toolbar: bool,
    pub parent: Option<i64>,
    pub title: Entity<InputState>,
    pub plan: Plan,
}

const CLOCK_ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9.5"/><path d="M12 6.5V12l4 2"/></svg>"#;
const TIME_ROW: f32 = 30.;
pub(super) const DEADLINE_DATE_HINT: &str = "Enter a deadline as YYYY-MM-DD.";

pub(super) fn deadline_date(value: &str) -> Result<Option<NaiveDate>, &'static str> {
    if value.trim().is_empty() {
        Ok(None)
    } else {
        planning::parse_date(value, today_date())
            .map(Some)
            .ok_or(DEADLINE_DATE_HINT)
    }
}
impl Plan {
    fn new(place: Placement, schedule: Schedule, w: &mut Window, cx: &mut Context<Board>) -> Self {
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

    pub(super) fn read(&self, cx: &App) -> Result<(Placement, Schedule), &'static str> {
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

    pub(super) fn collapse(&mut self) {
        self.section = None;
        self.dropdown = None;
        self.typing_date = false;
        self.picking_end = false;
    }

    fn reveal_invalid(&mut self, cx: &App) {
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

    pub(super) fn open_time(&mut self) {
        self.collapse();
        self.section = Some(Section::Time);
    }

    fn show_times(&mut self, endpoint: Endpoint, cx: &App) {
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

    fn set_block(&mut self, block: Option<(u16, u16)>, w: &mut Window, cx: &mut Context<Board>) {
        let (a, b) = block
            .map(|(a, b)| (hours::clock(a), hours::clock(b)))
            .unwrap_or_default();
        self.start.update(cx, |f, cx| f.set_value(a, w, cx));
        self.end.update(cx, |f, cx| f.set_value(b, w, cx));
        self.dropdown = None;
    }

    fn select_time(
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

fn input(
    value: String,
    hint: &'static str,
    w: &mut Window,
    cx: &mut Context<Board>,
) -> Entity<InputState> {
    let field = cx.new(|cx| {
        InputState::new(w, cx)
            .placeholder(hint)
            .default_value(value)
    });
    cx.subscribe_in(
        &field,
        w,
        |this, _, event: &InputEvent, _, cx| match event {
            InputEvent::PressEnter { .. } => this.save(cx),
            InputEvent::Change
                if matches!(
                    this.editors.panel,
                    Some(Panel::Task(_) | Panel::When(..) | Panel::Field(Field::Deadline(_), _))
                ) =>
            {
                cx.notify()
            }
            _ => {}
        },
    )
    .detach();
    field
}

impl Board {
    pub(super) fn search(
        &mut self,
        child: Option<i64>,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy() {
            return;
        }
        self.saved_searches = self
            .db
            .preference("saved_searches")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let query =
            cx.new(|cx| InputState::new(w, cx).placeholder("Search titles, notes and #tags…"));
        cx.subscribe_in(&query, w, |b, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                b.editors.search_selected = None;
                b.editors.search_scroll.set_offset(Default::default());
                cx.notify();
            }
        })
        .detach();
        query.update(cx, |field, cx| field.focus(w, cx));
        self.open(Panel::Search(child, query), at, cx);
    }

    pub(super) fn new_board(
        &mut self,
        name: String,
        draft: templates::Draft,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy() {
            return;
        }
        let field = input(name, "Board name", w, cx);
        field.update(cx, |field, cx| field.focus(w, cx));
        self.open(Panel::NewBoard(field, draft), at, cx)
    }

    pub(super) fn edit_field(
        &mut self,
        target: Field,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy() {
            return;
        }
        let (value, hint) = match target {
            Field::BoardName(id) => (self.project_name(id).to_owned(), "Board name"),
            Field::ColumnName(board, col) => (
                col.map(|id| self.column(board, id).name.clone())
                    .unwrap_or_default(),
                "Column name",
            ),
            Field::Deadline(id) => (
                self.item(id)
                    .deadline
                    .map(|d| d.to_string())
                    .unwrap_or_default(),
                "YYYY-MM-DD",
            ),
        };
        let field = input(value, hint, w, cx);
        if matches!(target, Field::Deadline(_)) {
            field.focus_handle(cx).focus(w, cx);
        } else {
            field.update(cx, |field, cx| field.focus(w, cx));
        }
        self.open(Panel::Field(target, field), at, cx)
    }

    pub(super) fn add_at(
        &mut self,
        place: Placement,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_task(None, place, None, Some(at), w, cx)
    }

    pub(super) fn add_child(&mut self, id: i64, w: &mut Window, cx: &mut Context<Self>) {
        let parent = self.item(id);
        let now = today_date();
        let lane = if parent.lane == Horizon::Inbox {
            Horizon::Inbox
        } else {
            Horizon::BOARD[(parent.lane as usize).saturating_sub(1)]
        };
        let date = if Placement::new(parent.lane, now).matches(parent) {
            now
        } else {
            parent.period.unwrap_or(now)
        };
        self.open_task(
            Some(id),
            Placement::new(lane, date),
            None,
            Some(self.position),
            w,
            cx,
        )
    }

    pub(super) fn open_task(
        &mut self,
        parent: Option<i64>,
        place: Placement,
        block: Option<(u16, u16)>,
        at: Option<Point<Pixels>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy() {
            return;
        }
        let task = TaskEditor {
            from_toolbar: at.is_none(),
            parent,
            title: input(String::new(), "Enter a title…", w, cx),
            plan: Plan::new(
                place,
                Schedule {
                    block,
                    ..Default::default()
                },
                w,
                cx,
            ),
        };
        task.title.update(cx, |f, cx| f.focus(w, cx));
        self.open(Panel::Task(task), at.unwrap_or_default(), cx)
    }

    pub(super) fn open_when(
        &mut self,
        id: i64,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy() {
            return;
        }
        let item = self.item(id);
        let mut plan = Plan::new(item.placement(today_date()), item.schedule, w, cx);
        plan.section = Some(Section::Date);

        self.open(Panel::When(id, plan), at, cx);
        self.focus.focus(w, cx);
    }

    pub(super) fn cancel_plan(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.editors.panel = None;
        self.error = None;
        self.editors.picker = None;
        self.focus.focus(w, cx);
        cx.notify()
    }

    pub(super) fn plan_mut(&mut self) -> Option<&mut Plan> {
        if self.busy() {
            return None;
        }
        match &mut self.editors.panel {
            Some(Panel::When(_, plan) | Panel::Task(TaskEditor { plan, .. })) => Some(plan),
            _ => None,
        }
    }

    pub(super) fn task_plan(&self, task: &TaskEditor, p: Palette, cx: &mut Context<Self>) -> Div {
        let project = match (task.parent, self.page) {
            (Some(id), _) => self.item(id).project,
            (_, Page::Project(id)) => Some(id),
            _ => None,
        };
        self.plan_editor(&task.plan, p, cx).when_some(
            project.filter(|id| !self.project_name(*id).is_empty()),
            |s, id| {
                s.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_1()
                        .text_xs()
                        .text_color(p.muted)
                        .child(icon("folder", p.muted))
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .child(self.project_name(id).to_string()),
                        ),
                )
            },
        )
    }

    fn toggle_section(&mut self, section: Section, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(plan) = self.plan_mut() {
            let closing = plan.section == Some(section);
            plan.collapse();
            if !closing {
                plan.section = Some(section);
                if section == Section::Time {
                    plan.show_times(Endpoint::Start, cx);
                }
            }
            plan.rows[section as usize].focus(w, cx);
            self.editors.picker = None;
            cx.notify();
        }
    }

    pub(super) fn schedule_keys(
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
                "enter" if scope.is_focused(w) || self.focus.is_focused(w) => self.save(cx),
                _ => return,
            }
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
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
                if plan.lane == Horizon::Today {
                    if plan.section == Some(Section::Date) {
                        stops.push(plan.date.focus_handle(cx));
                    }
                    if plan.extra_days == 0 {
                        stops.push(plan.rows[Section::Time as usize].clone());
                        if plan.section == Some(Section::Time) {
                            stops.extend([plan.start.focus_handle(cx), plan.end.focus_handle(cx)]);
                        }
                        stops.push(plan.rows[Section::Repeat as usize].clone());
                    }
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
                if *target == plan.date.focus_handle(cx) {
                    plan.typing_date = true;
                } else if *target == plan.start.focus_handle(cx) {
                    plan.show_times(Endpoint::Start, cx);
                } else if *target == plan.end.focus_handle(cx) {
                    plan.show_times(Endpoint::End, cx);
                }
                target.focus(w, cx);
            }
            "enter" | "space" if plan.submit.is_focused(w) => self.save(cx),
            "enter" | "space" => {
                let Some(section) = row else { return };
                self.toggle_section(section, w, cx);
            }
            "up" | "down"
                if row == Some(Section::Date) && row == plan.section && !plan.lane.undated() =>
            {
                let today = today_date();
                let date =
                    planning::parse_date(&plan.date.read(cx).value(), today).unwrap_or(today);
                let next = calendar::shift(date, plan.lane, if key == "up" { -1 } else { 1 });
                if (1..=9999).contains(&next.year()) {
                    plan.date
                        .update(cx, |f, cx| f.set_value(next.to_string(), w, cx));
                    self.editors.picker = None;
                }
            }
            "left" | "right" if row.is_some() && row == plan.section => {
                let step = if key == "left" { -1 } else { 1 };
                match row {
                    Some(Section::Date) => {
                        let i = (plan.lane as isize + step).rem_euclid(Horizon::ALL.len() as isize);
                        plan.lane = Horizon::ALL[i as usize];
                        plan.typing_date = false;
                        plan.picking_end = false;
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

    fn plan_row(
        &self,
        plan: &Plan,
        section: Section,
        value: String,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let open = plan.section == Some(section);
        let color = if open { p.accent } else { p.muted };
        let (label, symbol) = match section {
            Section::Date => ("When", icon("calendar", color)),
            Section::Time => (
                "Time",
                svg().data(CLOCK_ICON).size(px(16.)).text_color(color),
            ),
            Section::Repeat => ("Repeat", icon("refresh-cw", color)),
        };
        ui::row_expanded(label, label, value, symbol, p, open)
            .track_focus(&plan.rows[section as usize])
            .focus(move |s| s.bg(p.wash))
            .debug_selector(|| format!("schedule-{label}"))
            .on_click(cx.listener(move |b, _, w, cx| b.toggle_section(section, w, cx)))
    }

    pub(super) fn plan_editor(&self, plan: &Plan, p: Palette, cx: &mut Context<Self>) -> Div {
        let today = today_date();
        let date = planning::parse_date(&plan.date.read(cx).value(), today);
        let label = match date {
            Some(start) if plan.lane == Horizon::Today && plan.extra_days > 0 => {
                planning::range_label(start, start + Duration::days(plan.extra_days.into()))
            }
            _ => planning::when_label(plan.lane, date, today),
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(self.plan_row(plan, Section::Date, label, p, cx))
            .when(plan.section == Some(Section::Date), |s| {
                s.child(self.date_options(plan, date, p, cx))
            })
            .when(plan.lane == Horizon::Today && plan.extra_days == 0, |s| {
                let a = plan.start.read(cx).value();
                let b = plan.end.read(cx).value();
                let time = if plan.section == Some(Section::Time) {
                    String::new()
                } else if a.is_empty() && b.is_empty() {
                    "Add time".to_owned()
                } else {
                    format!("{a} – {b}")
                };
                let repeat = plan.repeat.label();
                s.child(self.plan_row(plan, Section::Time, time, p, cx))
                    .when(plan.section == Some(Section::Time), |s| {
                        s.child(self.time_editor(plan, p, cx))
                    })
                    .child(self.plan_row(plan, Section::Repeat, repeat.into(), p, cx))
                    .when(plan.section == Some(Section::Repeat), |s| {
                        s.child(self.repeat_editor(plan, p, cx))
                    })
            })
    }

    fn date_options(
        &self,
        plan: &Plan,
        date: Option<NaiveDate>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let choices = Horizon::ALL.into_iter().map(|lane| {
            ui::segment(
                ("choice", lane as usize),
                calendar::name(lane),
                plan.lane == lane,
                p,
            )
            .on_click(cx.listener(move |b, _, w, cx| {
                if let Some(plan) = b.plan_mut() {
                    plan.lane = lane;
                    plan.typing_date = false;
                    plan.picking_end = false;
                    if lane.undated() {
                        plan.section = None;
                    }
                    b.editors.picker = None;
                    b.error = None;
                    b.focus.focus(w, cx);
                    cx.notify()
                }
            }))
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .py_1()
            .child(ui::segments(p).children(choices))
            .when(!plan.lane.undated() && !plan.typing_date, |s| {
                s.child(
                    self.picker(
                        if plan.picking_end {
                            date.map(|d| d + Duration::days(plan.extra_days.into()))
                        } else {
                            date
                        },
                        p,
                        cx,
                    )
                    .debug_selector(|| "schedule-calendar".to_string()),
                )
            })
            .when(plan.typing_date, |s| {
                s.child(ui::field(&plan.date, self.busy(), p))
            })
            .when(plan.lane == Horizon::Today, |s| {
                let typing = plan.typing_date;
                s.child(
                    div()
                        .flex()
                        .items_center()
                        .when(!typing, |s| {
                            let label = if plan.picking_end {
                                "Cancel"
                            } else if plan.extra_days > 0 {
                                "Edit end date"
                            } else {
                                "＋ Add end date"
                            };
                            s.when(plan.picking_end, |s| {
                                s.child(div().text_xs().child("Select the last day"))
                                    .child(div().flex_1())
                            })
                            .child(
                                self.action(label, p, cx, |b, w, cx| {
                                    if let Some(plan) = b.plan_mut() {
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
                                        cx.notify();
                                    }
                                })
                                .debug_selector(|| "choose-end-date".into())
                                .text_xs()
                                .text_color(p.accent),
                            )
                            .when(
                                plan.extra_days > 0 && !plan.picking_end,
                                |s| {
                                    s.child(
                                        self.action("Clear end", p, cx, |b, _, cx| {
                                            if let Some(plan) = b.plan_mut() {
                                                plan.extra_days = 0;
                                                plan.picking_end = false;
                                                b.editors.picker = None;
                                                b.error = None;
                                                cx.notify();
                                            }
                                        })
                                        .text_xs()
                                        .text_color(p.muted),
                                    )
                                },
                            )
                        })
                        .when(!plan.picking_end, |s| {
                            s.child(div().flex_1()).child(
                                self.action(
                                    if typing {
                                        "Show calendar"
                                    } else {
                                        "Type date…"
                                    },
                                    p,
                                    cx,
                                    move |b, w, cx| {
                                        if let Some(plan) = b.plan_mut() {
                                            plan.typing_date = !typing;
                                            if !typing {
                                                plan.date.update(cx, |f, cx| f.focus(w, cx));
                                            } else {
                                                b.focus.focus(w, cx);
                                            }
                                            b.editors.picker = None;
                                            cx.notify()
                                        }
                                    },
                                )
                                .text_xs()
                                .text_color(p.muted),
                            )
                        }),
                )
            })
    }

    fn time_grid(
        &self,
        plan: &Plan,
        endpoint: Endpoint,
        start: Option<u16>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let end = endpoint == Endpoint::End;
        let selected = if end {
            hours::parse_clock(plan.end.read(cx).value().trim()).ok()
        } else {
            start
        };
        let grid = div()
            .id("quarter-hours")
            .pr_2()
            .flex_shrink_0()
            .h(px(TIME_ROW * 5.))
            .overflow_y_scroll()
            .track_scroll(&plan.scroll)
            .bg(p.wash)
            .rounded_md()
            .children((0..if end { 25 } else { 24 }).map(|hour| {
                div().flex().h(px(TIME_ROW)).children((0..4).map(|quarter| {
                    let minutes = hour * 60 + quarter * 15;
                    let disabled = end && minutes <= start.unwrap_or(0);
                    div()
                        .id(("time-choice", minutes as usize))
                        .debug_selector(|| format!("time-choice-{minutes}"))
                        .flex_1()
                        .text_center()
                        .line_height(px(TIME_ROW))
                        .rounded_md()
                        .when(minutes <= 1440, |s| {
                            s.child(hours::clock(minutes))
                                .when(Some(minutes) == selected, |s| {
                                    s.bg(p.accent).text_color(p.paper)
                                })
                                .when(disabled, |s| s.opacity(0.35))
                                .when(!disabled, |s| {
                                    s.cursor_pointer()
                                        .hover(move |s| {
                                            s.bg(if Some(minutes) == selected {
                                                p.accent
                                            } else {
                                                p.line
                                            })
                                        })
                                        .on_click(cx.listener(move |b, _, w, cx| {
                                            if let Some(plan) = b.plan_mut() {
                                                plan.select_time(endpoint, minutes, w, cx);
                                                b.error = None;
                                                cx.notify()
                                            }
                                        }))
                                })
                        })
                }))
            }));
        div().relative().flex_shrink_0().child(grid).child(
            div().absolute().inset_0().child(
                Scrollbar::vertical(&plan.scroll)
                    .id("time-scroll")
                    .mode(ScrollbarMode::Always)
                    .viewport_from_layout(),
            ),
        )
    }

    fn time_editor(&self, plan: &Plan, p: Palette, cx: &mut Context<Self>) -> Div {
        let start = hours::parse_clock(plan.start.read(cx).value().trim())
            .ok()
            .filter(|a| *a < 1440);
        let selected_duration = start.and_then(|a| {
            hours::parse_clock(&plan.end.read(cx).value())
                .ok()?
                .checked_sub(a)
        });
        let field = |endpoint: Endpoint, input: &Entity<InputState>| {
            let open = plan.dropdown == Some(endpoint);
            let name = if endpoint == Endpoint::Start {
                "Start"
            } else {
                "End"
            };
            div()
                .flex_1()
                .min_w_0()
                .debug_selector(|| format!("time-{name}"))
                .child(Input::new(input).disabled(self.busy()).suffix(icon(
                    if open { "chevron-up" } else { "chevron-down" },
                    if open { p.accent } else { p.muted },
                )))
                .capture_any_mouse_down(cx.listener(move |b, event: &MouseDownEvent, _, cx| {
                    if event.button == MouseButton::Left
                        && let Some(plan) = b.plan_mut()
                    {
                        plan.show_times(endpoint, cx);
                        cx.notify()
                    }
                }))
        };
        let start_field = field(Endpoint::Start, &plan.start);
        let end_field = field(Endpoint::End, &plan.end);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .px_1()
            .py_1()
            .text_sm()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(start_field)
                    .child(icon("arrow-right", p.muted))
                    .child(end_field),
            )
            .when_some(plan.dropdown, |s, endpoint| {
                s.child(self.time_grid(plan, endpoint, start, p, cx))
            })
            .when(
                !plan.end.read(cx).value().is_empty() || !plan.start.read(cx).value().is_empty(),
                |s| {
                    s.child(
                        div()
                            .flex()
                            .gap_1()
                            .items_center()
                            .text_xs()
                            .when(start.is_some(), |s| {
                                s.children([("15m", 15), ("30m", 30), ("1h", 60), ("2h", 120)].map(
                                    |(label, duration)| {
                                        let valid = start.is_some_and(|a| a + duration <= 1440);
                                        self.action(label, p, cx, move |b, w, cx| {
                                            if valid
                                                && let Some(plan) = b.plan_mut()
                                                && let Some(a) = start
                                            {
                                                plan.set_block(Some((a, a + duration)), w, cx);
                                                b.error = None;
                                                cx.notify()
                                            }
                                        })
                                        .bg(p.wash)
                                        .when(selected_duration == Some(duration), |s| {
                                            s.bg(p.accent.opacity(0.12))
                                                .text_color(p.accent)
                                                .font_weight(FontWeight::SEMIBOLD)
                                        })
                                        .when(!valid, |s| s.opacity(0.4))
                                    },
                                ))
                            })
                            .child(div().flex_1())
                            .child(
                                self.action("Clear time", p, cx, |b, w, cx| {
                                    if let Some(plan) = b.plan_mut() {
                                        plan.set_block(None, w, cx);
                                        plan.collapse();
                                        b.error = None;
                                        cx.notify();
                                    }
                                })
                                .text_color(p.accent),
                            ),
                    )
                },
            )
    }

    fn apply_plan(&mut self, cx: &mut Context<Self>) {
        let Some(Panel::When(id, plan)) = &self.editors.panel else {
            return;
        };
        let (place, schedule) = match plan.read(cx) {
            Ok(v) => v,
            Err(e) => {
                if let Some(plan) = self.plan_mut() {
                    plan.reveal_invalid(cx);
                }
                self.error = Some(e.into());
                cx.notify();
                return;
            }
        };
        let item = self.item(*id);
        if place.matches(item)
            && item.schedule.extra_days == schedule.extra_days
            && item.schedule.block == schedule.block
            && item.schedule.repeat == schedule.repeat
        {
            self.editors.panel = None;
            self.error = None;
            cx.notify();
        } else {
            self.write(item.edit(item.title.clone(), place, schedule), cx)
        }
    }

    pub(super) fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let value = match &self.editors.panel {
            Some(Panel::Field(_, field) | Panel::NewBoard(field, _)) => field,
            Some(Panel::When(..)) => return self.apply_plan(cx),
            Some(Panel::Task(task)) => &task.title,
            _ => return,
        }
        .read(cx)
        .value()
        .trim()
        .to_owned();
        if let Some(Panel::Field(Field::Deadline(id), _)) = self.editors.panel {
            match deadline_date(&value) {
                Ok(date) => self.write(Change::Deadline(id, date), cx),
                Err(message) => {
                    self.error = Some(message.into());
                    cx.notify();
                }
            }
            return;
        }
        if matches!(self.editors.panel, Some(Panel::Task(_))) {
            match crate::application::document::task_title(&value) {
                Ok(title) => self.save_task(title.to_owned(), cx),
                Err(message) => {
                    self.error = Some(message.into());
                    cx.notify();
                }
            }
            return;
        }
        if value.is_empty() {
            self.error = Some("Enter a name".into());
            cx.notify();
            return;
        }
        match &self.editors.panel {
            Some(Panel::Field(Field::ColumnName(board, col), _)) => {
                self.save_column(*board, *col, value, cx)
            }
            Some(Panel::Field(Field::BoardName(id), _)) => {
                self.save_board_name(Some(*id), value, cx)
            }
            Some(Panel::NewBoard(..)) => self.save_board_name(None, value, cx),
            _ => {}
        }
    }

    fn save_board_name(&mut self, project: Option<i64>, title: String, cx: &mut Context<Self>) {
        if self
            .projects
            .iter()
            .any(|p| Some(p.id) != project && p.name.to_lowercase() == title.to_lowercase())
        {
            self.error = Some("This board name is in use".into());
            cx.notify();
        } else if let Some(id) = project {
            self.write(Change::Project(id, Some(title)), cx)
        } else {
            self.start_board(title, cx)
        }
    }

    fn save_task(&mut self, title: String, cx: &mut Context<Self>) {
        let Some(Panel::Task(task)) = &mut self.editors.panel else {
            return;
        };
        let (place, schedule) = match task.plan.read(cx) {
            Ok(v) => v,
            Err(e) => {
                task.plan.reveal_invalid(cx);
                self.error = Some(e.into());
                cx.notify();
                return;
            }
        };
        let parent = task.parent;
        self.create_task(title, place, parent, schedule, cx)
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn switching_panels_drops_unsaved_fields() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let day = today_date();
    let db = Workspace::open(root.path(), true, day).unwrap();
    let items = db.load().unwrap();
    let id = items[0].id;
    let title = items[0].title.clone();
    app.update(gpui_kit::init);
    let window = app.add_window(|w, cx| Board::new(db, items, vec![], true, w, cx));
    window
        .update(&mut app, |board, w, cx| {
            let at = point(px(10.), px(20.));
            let place = Placement::new(Horizon::Today, day);
            board.open_task(None, place, Some((540, 600)), Some(at), w, cx);
            let Some(Panel::Task(task)) = &mut board.editors.panel else {
                panic!()
            };
            assert_eq!(task.plan.read(cx).unwrap().1.block, Some((540, 600)));
            task.title
                .update(cx, |field, cx| field.set_value("draft", w, cx));
            task.plan.repeat = Repeat::Weekly;
            board.open_when(id, at, w, cx);
            let Some(Panel::When(_, plan)) = &board.editors.panel else {
                panic!()
            };
            assert_eq!(
                plan.read(cx).unwrap().1.block,
                board.item(id).schedule.block
            );
            board.edit_field(Field::Deadline(id), at, w, cx);
            let Some(Panel::Field(_, field)) = &board.editors.panel else {
                panic!()
            };
            assert!(field.read(cx).value().is_empty());
            board.add_at(place, at, w, cx);
            let Some(Panel::Task(task)) = &board.editors.panel else {
                panic!()
            };
            assert!(task.title.read(cx).value().is_empty());
            assert!(task.plan.start.read(cx).value().is_empty());
            assert_eq!(task.plan.repeat, Repeat::Off);
            assert_eq!(task.plan.section, None);

            task.title
                .update(cx, |field, cx| field.set_value(title, w, cx));
            task.plan
                .date
                .update(cx, |field, cx| field.set_value("invalid", w, cx));
            board.save(cx);
            let Some(Panel::Task(task)) = &board.editors.panel else {
                panic!()
            };
            assert_eq!(task.plan.section, Some(Section::Date));
            task.plan
                .date
                .update(cx, |field, cx| field.set_value("tomorrow", w, cx));
            task.plan
                .start
                .update(cx, |field, cx| field.set_value("invalid", w, cx));
            board.save(cx);
            let Some(Panel::Task(task)) = &board.editors.panel else {
                panic!()
            };
            assert_eq!(task.plan.section, Some(Section::Time));
            assert_eq!(task.plan.date.read(cx).value().as_ref(), "tomorrow");
        })
        .unwrap();
    app.quit();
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

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn new_task_switches_one_picker_at_a_time() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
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
    let state = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let Some(Panel::Task(task)) = &board.read(cx).editors.panel else {
                panic!()
            };
            (task.plan.section, task.plan.dropdown)
        })
    };
    draw(cx);
    assert_eq!(state(cx), (None, None));
    click("schedule-When", cx);
    assert_eq!(state(cx), (Some(Section::Date), None));
    click("schedule-Time", cx);
    assert_eq!(state(cx), (Some(Section::Time), Some(Endpoint::Start)));
    click("time-choice-540", cx);
    assert_eq!(state(cx), (Some(Section::Time), None));
    click("time-End", cx);
    assert_eq!(state(cx), (Some(Section::Time), Some(Endpoint::End)));
    click("time-choice-630", cx);
    click("time-Start", cx);
    assert_eq!(state(cx), (Some(Section::Time), Some(Endpoint::Start)));
    click("schedule-Repeat", cx);
    assert_eq!(state(cx), (Some(Section::Repeat), None));
    assert!(cx.debug_bounds("time-Start").is_none());
    cx.update(|_, cx| {
        let Some(Panel::Task(task)) = &board.read(cx).editors.panel else {
            panic!()
        };
        assert_eq!(task.plan.read(cx).unwrap().1.block, Some((540, 630)));
    });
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
    for lane in [Horizon::Inbox, Horizon::Lifetime] {
        keys(cx, "left");
        assert!(cx.debug_bounds("schedule-calendar").is_none());
        assert!(cx.debug_bounds("schedule-Time").is_none());
        keys(cx, "tab");
        cx.update(|w, cx| {
            let Some(Panel::Task(task)) = &board.read(cx).editors.panel else {
                panic!()
            };
            assert_eq!(task.plan.lane, lane);
            assert!(task.plan.submit.is_focused(w));
        });
        keys(cx, "shift-tab");
    }
    keys(cx, "right right down tab");
    cx.update(|w, cx| {
        let Some(Panel::Task(task)) = &board.read(cx).editors.panel else {
            panic!()
        };
        assert!(task.plan.date.focus_handle(cx).is_focused(w));
    });
    keys(cx, "tab space tab");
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
