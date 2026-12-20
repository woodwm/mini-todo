use super::*;

#[derive(Clone, Copy)]
pub(super) enum Field {
    BoardName(i64),
    ColumnName(i64, Option<i64>),
    Deadline(i64),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Endpoint {
    Start,
    End,
}

pub(super) struct Plan {
    pub lane: Horizon,
    pub date: Entity<InputState>,
    pub start: Entity<InputState>,
    pub end: Entity<InputState>,
    pub repeat: Repeat,

    dropdown: Option<Endpoint>,
    scroll: ScrollHandle,
}

pub(super) struct TaskEditor {
    expanded: bool,
    pub parent: Option<i64>,
    pub title: Entity<InputState>,
    pub plan: Plan,
}

impl Plan {
    fn new(place: Placement, schedule: Schedule, w: &mut Window, cx: &mut Context<Board>) -> Self {
        let (start, end) = schedule
            .block
            .map(|(a, b)| (hours::clock(a), hours::clock(b)))
            .unwrap_or_default();
        Self {
            lane: place.lane,
            date: input(place.date.to_string(), "YYYY-MM-DD", w, cx),
            start: input(start, "Start", w, cx),
            end: input(end, "End", w, cx),
            repeat: schedule.repeat,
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
        let mut schedule = Schedule::default();
        if self.lane == Horizon::Today {
            let start = self.start.read(cx).value();
            let end = self.end.read(cx).value();
            if !start.trim().is_empty() || !end.trim().is_empty() {
                schedule.block = hours::parse_range(&format!("{start}-{end}")).map_err(
                    |_| "Enter a start and a later end on the same day, e.g. 09:00 to 10:30.",
                )?;
            }
            schedule.repeat = self.repeat;
        }
        Ok((Placement::new(self.lane, date), schedule))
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
                let duration = self
                    .read(cx)
                    .ok()
                    .and_then(|(_, s)| s.block)
                    .map_or(60, |(a, b)| b - a);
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

pub(super) fn property_row(label: &'static str, value: String, p: Palette) -> Stateful<Div> {
    div()
        .id(label)
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .py_1()
        .rounded_md()
        .bg(p.wash)
        .cursor_pointer()
        .text_sm()
        .hover(move |s| s.bg(p.line))
        .child(div().text_xs().text_color(p.muted).child(label))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_right()
                .child(value),
        )
        .child(div().text_color(p.muted).child("▾"))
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
                    this.panel,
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
        if self.busy {
            return;
        }
        self.saved_searches = store::recovery::preference(&self.db, "saved_searches")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let query =
            cx.new(|cx| InputState::new(w, cx).placeholder("Search titles, notes and #tags…"));
        cx.subscribe_in(&query, w, |_, _, _: &InputEvent, _, cx| cx.notify())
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
        if self.busy {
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
        if self.busy {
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
        field.update(cx, |field, cx| field.focus(w, cx));
        self.open(Panel::Field(target, field), at, cx)
    }

    pub(super) fn add_at(
        &mut self,
        place: Placement,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_task(None, place, None, at, w, cx)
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
            self.position,
            w,
            cx,
        )
    }

    pub(super) fn open_task(
        &mut self,
        parent: Option<i64>,
        place: Placement,
        block: Option<(u16, u16)>,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let task = TaskEditor {
            expanded: block.is_some(),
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
        self.open(Panel::Task(task), at, cx)
    }

    pub(super) fn open_when(
        &mut self,
        id: i64,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let item = self.item(id);
        let plan = Plan::new(item.placement(today_date()), item.schedule, w, cx);

        self.open(Panel::When(id, plan), at, cx);
        self.focus.focus(w, cx);
    }

    pub(super) fn cancel_plan(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.panel = None;
        self.error = None;
        self.picker = None;
        self.focus.focus(w, cx);
        cx.notify()
    }

    pub(super) fn plan_mut(&mut self) -> Option<&mut Plan> {
        if self.busy {
            return None;
        }
        match &mut self.panel {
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
        let plan = &task.plan;
        let today = today_date();
        let mut label = planning::when_label(
            plan.lane,
            planning::parse_date(&plan.date.read(cx).value(), today),
            today,
        );
        if !task.expanded
            && let Ok((_, schedule)) = plan.read(cx)
            && schedule != Schedule::default()
        {
            label.push_str(&format!(" · {}", hours::summary(schedule)));
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                property_row("When", label, p).on_click(cx.listener(|b, _, w, cx| {
                    if !b.busy
                        && let Some(Panel::Task(t)) = &mut b.panel
                    {
                        t.expanded = !t.expanded;
                        t.plan.dropdown = None;
                        b.picker = None;
                        b.focus.focus(w, cx);
                        cx.notify()
                    }
                })),
            )
            .when(task.expanded, |s| s.child(self.plan_editor(plan, p, cx)))
            .when_some(
                project.filter(|id| !self.project_name(*id).is_empty()),
                |s, id| {
                    s.child(
                        div()
                            .text_xs()
                            .text_color(p.muted)
                            .px_2()
                            .child(format!("Board · {}", self.project_name(id))),
                    )
                },
            )
    }

    pub(super) fn plan_editor(&self, plan: &Plan, p: Palette, cx: &mut Context<Self>) -> Div {
        let date = planning::parse_date(&plan.date.read(cx).value(), today_date());
        let choices = Horizon::ALL.into_iter().map(|lane| {
            div()
                .id(("choice", lane as usize))
                .px_1()
                .py_2()
                .rounded_md()
                .cursor_pointer()
                .text_xs()
                .bg(p.wash)
                .when(plan.lane == lane, |s| s.bg(p.ink).text_color(p.paper))
                .child(calendar::name(lane))
                .on_click(cx.listener(move |b, _, w, cx| {
                    if let Some(plan) = b.plan_mut() {
                        plan.lane = lane;
                        plan.dropdown = None;
                        b.picker = None;
                        b.error = None;
                        b.focus.focus(w, cx);
                        cx.notify()
                    }
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex().flex_wrap().gap_1().children(choices))
            .when(!plan.lane.undated(), |s| {
                s.when(plan.lane == Horizon::Today, |s| {
                    s.child(Input::new(&plan.date).disabled(self.busy))
                })
                .when(plan.lane != Horizon::Today, |s| {
                    s.child(div().text_sm().child(planning::when_label(
                        plan.lane,
                        date,
                        today_date(),
                    )))
                })
                .child(self.picker(date, p, cx))
            })
            .when(plan.lane == Horizon::Today, |s| {
                s.child(self.time_editor(plan, p, cx))
                    .child(self.repeat_editor(plan, p, cx))
            })
    }

    fn time_editor(&self, plan: &Plan, p: Palette, cx: &mut Context<Self>) -> Div {
        let start = hours::parse_clock(plan.start.read(cx).value().trim())
            .ok()
            .filter(|a| *a < 1440);
        let field = |endpoint: Endpoint, input: &Entity<InputState>| {
            let open = plan.dropdown == Some(endpoint);
            let selected =
                hours::parse_clock(input.read(cx).value().trim()).unwrap_or(start.unwrap_or(540));
            div()
                .flex()
                .items_center()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(input).disabled(self.busy)),
                )
                .child(
                    div()
                        .id(("time-toggle", endpoint as usize))
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.wash))
                        .child(if open { "▴" } else { "▾" })
                        .on_click(cx.listener(move |b, _, w, cx| {
                            if let Some(plan) = b.plan_mut() {
                                plan.dropdown = (!open).then_some(endpoint);
                                plan.scroll.set_offset(point(
                                    px(0.),
                                    px(-28. * (selected / 60).saturating_sub(1) as f32),
                                ));
                                b.focus.focus(w, cx);
                                cx.notify()
                            }
                        })),
                )
        };
        let start_field = field(Endpoint::Start, &plan.start);
        let end_field = field(Endpoint::End, &plan.end);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .text_xs()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(28.))
                    .child(div().text_color(p.muted).child("Time"))
                    .when(
                        !plan.start.read(cx).value().is_empty()
                            || !plan.end.read(cx).value().is_empty(),
                        |s| {
                            s.child(
                                self.action("Clear time", p, cx, |b, w, cx| {
                                    if let Some(plan) = b.plan_mut() {
                                        plan.set_block(None, w, cx);
                                        b.error = None;
                                        cx.notify()
                                    }
                                })
                                .text_color(p.accent),
                            )
                        },
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(start_field)
                    .child("→")
                    .child(end_field),
            )
            .when_some(plan.dropdown, |s, endpoint| {
                let end = endpoint == Endpoint::End;
                let selected = if end {
                    hours::parse_clock(plan.end.read(cx).value().trim()).ok()
                } else {
                    start
                };
                s.child(
                    div()
                        .id("quarter-hours")
                        .flex_shrink_0()
                        .h(px(112.))
                        .overflow_y_scroll()
                        .track_scroll(&plan.scroll)
                        .bg(p.wash)
                        .rounded_md()
                        .children((0..if end { 25 } else { 24 }).map(|hour| {
                            div().flex().h(px(28.)).children((0..4).map(|quarter| {
                                let minutes = hour * 60 + quarter * 15;
                                let disabled = end && minutes <= start.unwrap_or(0);
                                div()
                                    .id(("time-choice", minutes as usize))
                                    .flex_1()
                                    .text_center()
                                    .py_1()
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
                                                            plan.select_time(
                                                                endpoint, minutes, w, cx,
                                                            );
                                                            b.error = None;
                                                            cx.notify()
                                                        }
                                                    }))
                                            })
                                    })
                            }))
                        })),
                )
            })
            .child(
                div()
                    .flex()
                    .gap_1()
                    .items_center()
                    .child(div().text_color(p.muted).child("Duration"))
                    .children([("15m", 15), ("30m", 30), ("1h", 60), ("2h", 120)].map(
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
                            .when(!valid, |s| s.opacity(0.4))
                        },
                    )),
            )
    }

    fn apply_plan(&mut self, cx: &mut Context<Self>) {
        let Some(Panel::When(id, plan)) = &self.panel else {
            return;
        };
        let (place, schedule) = match plan.read(cx) {
            Ok(v) => v,
            Err(e) => {
                self.error = Some(e.into());
                cx.notify();
                return;
            }
        };
        let item = self.item(*id);
        if place.matches(item)
            && item.schedule.block == schedule.block
            && item.schedule.repeat == schedule.repeat
        {
            self.panel = None;
            self.error = None;
            cx.notify();
        } else {
            self.write(item.edit(item.title.clone(), place, schedule), cx)
        }
    }

    pub(super) fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let value = match &self.panel {
            Some(Panel::Field(_, field) | Panel::NewBoard(field, _)) => field,
            Some(Panel::When(..)) => return self.apply_plan(cx),
            Some(Panel::Task(task)) => &task.title,
            _ => return,
        }
        .read(cx)
        .value()
        .trim()
        .to_owned();
        if let Some(Panel::Field(Field::Deadline(id), _)) = self.panel {
            let date = if value.is_empty() {
                None
            } else if let Some(day) = planning::parse_date(&value, today_date())
                && (1..=9999).contains(&day.year())
            {
                Some(day)
            } else {
                self.error = Some("Enter a deadline as YYYY-MM-DD".into());
                cx.notify();
                return;
            };
            self.write(Change::Deadline(id, date), cx);
            return;
        }
        if value.is_empty() {
            self.error = Some(
                if matches!(
                    self.panel,
                    Some(Panel::NewBoard(..) | Panel::Field(Field::BoardName(_), _))
                ) {
                    "Enter a name"
                } else {
                    "Enter a title"
                }
                .into(),
            );
            cx.notify();
            return;
        }
        match &self.panel {
            Some(Panel::Field(Field::ColumnName(board, col), _)) => {
                self.save_column(*board, *col, value, cx)
            }
            Some(Panel::Field(Field::BoardName(id), _)) => {
                self.save_board_name(Some(*id), value, cx)
            }
            Some(Panel::NewBoard(..)) => self.save_board_name(None, value, cx),
            Some(Panel::Task(_)) => self.save_task(value, cx),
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
        let Some(Panel::Task(task)) = &mut self.panel else {
            return;
        };
        let (place, schedule) = match task.plan.read(cx) {
            Ok(v) => v,
            Err(e) => {
                task.expanded = true;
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
    let mut app = TestAppContext::single();
    let root = std::env::temp_dir().join(format!("popup-test-{}", mini_todo_core::ids::new_id()));
    let day = today_date();
    let db = Arc::new(store::open(&root, true, day).unwrap());
    let items = store::load(&db).unwrap();
    let id = items[0].id;
    let title = items[0].title.clone();
    app.update(gpui_kit::init);
    let window = app.add_window(|w, cx| Board::new(db, items, vec![], true, w, cx));
    window
        .update(&mut app, |board, w, cx| {
            let at = point(px(10.), px(20.));
            let place = Placement::new(Horizon::Today, day);
            board.open_task(None, place, Some((540, 600)), at, w, cx);
            let Some(Panel::Task(task)) = &mut board.panel else {
                panic!()
            };
            assert!(task.expanded);
            task.title
                .update(cx, |field, cx| field.set_value("draft", w, cx));
            task.plan.repeat = Repeat::Weekly;
            board.open_when(id, at, w, cx);
            let Some(Panel::When(_, plan)) = &board.panel else {
                panic!()
            };
            assert_eq!(
                plan.read(cx).unwrap().1.block,
                board.item(id).schedule.block
            );
            board.edit_field(Field::Deadline(id), at, w, cx);
            let Some(Panel::Field(_, field)) = &board.panel else {
                panic!()
            };
            assert!(field.read(cx).value().is_empty());
            board.add_at(place, at, w, cx);
            let Some(Panel::Task(task)) = &board.panel else {
                panic!()
            };
            assert!(task.title.read(cx).value().is_empty());
            assert!(task.plan.start.read(cx).value().is_empty());
            assert_eq!(task.plan.repeat, Repeat::Off);
            assert!(!task.expanded);

            task.title
                .update(cx, |field, cx| field.set_value(title, w, cx));
            task.plan
                .date
                .update(cx, |field, cx| field.set_value("invalid", w, cx));
            board.save(cx);
            let Some(Panel::Task(task)) = &board.panel else {
                panic!()
            };
            assert!(task.expanded);
            task.plan
                .date
                .update(cx, |field, cx| field.set_value("tomorrow", w, cx));
            task.plan
                .start
                .update(cx, |field, cx| field.set_value("invalid", w, cx));
            board.save(cx);
            let Some(Panel::Task(task)) = &board.panel else {
                panic!()
            };
            assert!(task.expanded);
            assert_eq!(task.plan.date.read(cx).value().as_ref(), "tomorrow");
        })
        .unwrap();
    app.quit();
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn time_lists_preserve_duration_and_end_at_midnight() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Arc::new(store::open(root.path(), false, today).unwrap());
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), vec![], vec![], false, w, cx));
    win.update(&mut app, |b, w, cx| {
        b.open_task(
            None,
            Placement::new(Horizon::Today, today),
            Some((540, 630)),
            point(px(40.), px(40.)),
            w,
            cx,
        );
        let Some(Panel::Task(t)) = &b.panel else {
            panic!()
        };
        t.title.update(cx, |f, cx| f.set_value("Late task", w, cx));
    })
    .unwrap();
    for endpoint in [Endpoint::Start, Endpoint::End] {
        win.update(&mut app, |b, _, _| {
            b.plan_mut().unwrap().dropdown = Some(endpoint)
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
    let saved = store::load(&db).unwrap();
    assert_eq!(saved[0].schedule.block, Some((1425, 1440)));
    assert_eq!(saved[0].schedule.repeat, Repeat::Daily);
}
