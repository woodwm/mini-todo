use super::*;

#[derive(Clone, Copy)]
pub(super) enum Field {
    Time(i64),
    BoardName(i64),
    ColumnName(i64, Option<i64>),
    Deadline(i64),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    When,
    Time,
    Repeat,
}

pub(super) struct TaskEditor {
    section: Option<Section>,
    pub parent: Option<i64>,
    pub title: Entity<InputState>,
    pub date: Entity<InputState>,
    pub time: Entity<InputState>,
    pub repeat: Repeat,
    pub lane: Horizon,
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
            InputEvent::Change if matches!(this.panel, Some(Panel::Task(_))) => cx.notify(),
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
            Field::Time(id) => (
                self.item(id)
                    .schedule
                    .block
                    .map(hours::range)
                    .unwrap_or_default(),
                "09:00-10:00",
            ),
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
            section: block.map(|_| Section::Time),
            parent,
            title: input(String::new(), "Enter a title…", w, cx),
            date: input(place.date.to_string(), "YYYY-MM-DD", w, cx),
            time: input(
                block.map(hours::range).unwrap_or_default(),
                "09:00-10:00",
                w,
                cx,
            ),
            repeat: Repeat::Off,
            lane: place.lane,
        };
        task.title.update(cx, |field, cx| field.focus(w, cx));
        self.open(Panel::Task(task), at, cx)
    }

    pub(super) fn task_plan(&self, task: &TaskEditor, p: Palette, cx: &mut Context<Self>) -> Div {
        let project = match (task.parent, self.page) {
            (Some(id), _) => self.item(id).project,
            (_, Page::Project(id)) => Some(id),
            _ => None,
        };
        let today = today_date();
        let date = planning::parse_date(&task.date.read(cx).value(), today);
        let when = planning::when_label(task.lane, date, today);
        let mut plan = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(self.schedule_row(task, Section::When, when, p, cx))
            .when(task.section == Some(Section::When), |s| {
                s.child(self.when_editor(task, date, p, cx))
            });
        if task.lane == Horizon::Today && task.section.is_some() {
            let time = task.time.read(cx).value();
            let time = if time.trim().is_empty() {
                "Add time".into()
            } else {
                time.trim().to_string()
            };
            plan = plan
                .child(self.schedule_row(task, Section::Time, time, p, cx))
                .when(task.section == Some(Section::Time), |s| {
                    s.child(Input::new(&task.time).disabled(self.busy))
                })
                .child(self.schedule_row(task, Section::Repeat, task.repeat.label().into(), p, cx))
                .when(task.section == Some(Section::Repeat), |s| {
                    s.child(self.repeat_editor(task, p, cx))
                });
        }
        plan.when(task.section.is_none() && task.lane == Horizon::Today, |s| {
            let time = task.time.read(cx).value();
            let mut summary = time.trim().to_string();
            if task.repeat != Repeat::Off {
                summary.push_str(&format!("  ↻ {}", task.repeat.label()));
            }
            s.when(!summary.is_empty(), |s| {
                s.child(div().text_xs().text_color(p.muted).px_2().child(summary))
            })
        })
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

    fn schedule_row(
        &self,
        task: &TaskEditor,
        section: Section,
        value: String,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let open = task.section == Some(section);
        let label = match section {
            Section::When => "When",
            Section::Time => "Time",
            Section::Repeat => "Repeat",
        };
        property_row(label, value, p).on_click(cx.listener(move |this, _, w, cx| {
            if !this.busy
                && let Some(Panel::Task(task)) = &mut this.panel
            {
                this.picker = None;
                task.section = (!open).then_some(section);
                if task.section == Some(Section::Time) {
                    task.time.update(cx, |field, cx| field.focus(w, cx));
                } else {
                    this.focus.focus(w, cx);
                }
                cx.notify();
            }
        }))
    }

    fn when_editor(
        &self,
        task: &TaskEditor,
        date: Option<NaiveDate>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let choices = Horizon::ALL.into_iter().map(|lane| {
            div()
                .id(("choice", lane as usize))
                .px_1()
                .py_2()
                .rounded_md()
                .cursor_pointer()
                .text_size(px(12.))
                .bg(p.wash)
                .when(task.lane == lane, |s| s.bg(p.ink).text_color(p.paper))
                .child(calendar::name(lane))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.busy
                        && let Some(Panel::Task(task)) = &mut this.panel
                    {
                        task.lane = lane;
                        this.picker = None;
                        cx.notify()
                    }
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .py_1()
            .child(div().flex().flex_wrap().gap_1().children(choices))
            .when(!task.lane.undated(), |s| {
                s.when(task.lane == Horizon::Today, |s| {
                    s.child(self.date_editor(task, p, cx))
                })
                .child(self.picker(date, task.lane != Horizon::Today, p, cx))
            })
    }

    pub(super) fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let value = match &self.panel {
            Some(Panel::Field(_, field) | Panel::NewBoard(field, _)) => field,
            Some(Panel::Task(task)) => &task.title,
            _ => return,
        }
        .read(cx)
        .value()
        .trim()
        .to_owned();
        if let Some(Panel::Field(Field::Time(id), _)) = self.panel {
            let Ok(block) = hours::parse_range(&value) else {
                self.error = Some("Enter a range like 09:00-10:30 or leave it blank.".into());
                cx.notify();
                return;
            };
            self.change_schedule(id, |schedule| schedule.block = block, cx);
            return;
        }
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
        let date = if task.lane.undated() {
            today_date()
        } else {
            let Some(date) = planning::parse_date(&task.date.read(cx).value(), today_date()) else {
                task.section = Some(Section::When);
                self.error = Some("Use a date like 2026-12-16".into());
                cx.notify();
                return;
            };
            if !(1..=9999).contains(&date.year()) {
                self.error = Some("Use a year from 0001 to 9999".into());
                cx.notify();
                return;
            }
            date
        };
        let place = Placement::new(task.lane, date);
        let mut schedule = Schedule::default();
        if task.lane == Horizon::Today {
            let Ok(block) = hours::parse_range(task.time.read(cx).value().trim()) else {
                task.section = Some(Section::Time);
                self.error = Some("Enter a time range like 09:00-10:30 or leave it blank.".into());
                cx.notify();
                return;
            };
            schedule.repeat = task.repeat;
            schedule.block = block;
        }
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
            assert!(task.section == Some(Section::Time));
            task.title
                .update(cx, |field, cx| field.set_value("draft", w, cx));
            task.repeat = Repeat::Weekly;
            board.edit_field(Field::Time(id), at, w, cx);
            let Some(Panel::Field(_, field)) = &board.panel else {
                panic!()
            };
            assert_eq!(
                field.read(cx).value().as_ref(),
                board
                    .item(id)
                    .schedule
                    .block
                    .map(hours::range)
                    .unwrap_or_default()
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
            assert!(task.time.read(cx).value().is_empty());
            assert_eq!(task.repeat, Repeat::Off);
            assert!(task.section.is_none());

            task.title
                .update(cx, |field, cx| field.set_value(title, w, cx));
            task.date
                .update(cx, |field, cx| field.set_value("invalid", w, cx));
            board.save(cx);
            let Some(Panel::Task(task)) = &board.panel else {
                panic!()
            };
            assert!(task.section == Some(Section::When));
            task.date
                .update(cx, |field, cx| field.set_value("tomorrow", w, cx));
            task.time
                .update(cx, |field, cx| field.set_value("invalid", w, cx));
            board.save(cx);
            let Some(Panel::Task(task)) = &board.panel else {
                panic!()
            };
            assert!(task.section == Some(Section::Time));
            assert_eq!(task.date.read(cx).value().as_ref(), "tomorrow");
        })
        .unwrap();
    app.quit();
    std::fs::remove_dir_all(root).unwrap();
}
