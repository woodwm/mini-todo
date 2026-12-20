use super::*;

#[derive(Clone, Copy)]
pub(super) enum Field {
    Rename(i64),
    BoardName(i64),
    ColumnName(i64, Option<i64>),
    Deadline(i64),
}

#[derive(Clone, Copy)]
pub(super) enum TaskTarget {
    New(Option<i64>),
    Edit(i64),
}

pub(super) struct TaskEditor {
    pub target: TaskTarget,
    pub title: Entity<InputState>,
    pub date: Entity<InputState>,
    pub time: Entity<InputState>,
    pub repeat: Repeat,
    pub lane: Horizon,
    pub expanded: bool,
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
    cx.subscribe_in(&field, w, |this, _, event: &InputEvent, _, cx| {
        if matches!(event, InputEvent::PressEnter { .. }) {
            this.save(cx)
        }
    })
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
            Field::Rename(id) => (self.item(id).title.clone(), "Enter a title…"),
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
        self.open_task(TaskTarget::New(None), place, None, at, w, cx)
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
            TaskTarget::New(Some(id)),
            Placement::new(lane, date),
            None,
            self.position,
            w,
            cx,
        )
    }

    pub(super) fn edit_task(
        &mut self,
        id: i64,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_task(
            TaskTarget::Edit(id),
            self.item(id).placement(today_date()),
            None,
            at,
            w,
            cx,
        )
    }

    pub(super) fn open_task(
        &mut self,
        target: TaskTarget,
        place: Placement,
        block: Option<(u16, u16)>,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        // Flush the document before seeding the schedule editor with its title.
        if !self.flush_document(cx) {
            return;
        }
        let (title, schedule) = match target {
            TaskTarget::New(_) => (
                String::new(),
                Schedule {
                    block,
                    ..Default::default()
                },
            ),
            TaskTarget::Edit(id) => {
                let item = self.item(id);
                (item.title.clone(), item.schedule)
            }
        };
        let task = TaskEditor {
            target,
            title: input(title, "Enter a title…", w, cx),
            date: input(place.date.to_string(), "YYYY-MM-DD", w, cx),
            time: input(
                schedule.block.map(hours::range).unwrap_or_default(),
                "09:00-10:00",
                w,
                cx,
            ),
            repeat: schedule.repeat,
            lane: place.lane,
            expanded: matches!(target, TaskTarget::Edit(_)) || block.is_some(),
        };
        task.title.update(cx, |field, cx| field.focus(w, cx));
        self.open(Panel::Task(task), at, cx)
    }

    pub(super) fn task_plan(&self, task: &TaskEditor, p: Palette, cx: &mut Context<Self>) -> Div {
        if !task.expanded {
            let mut label = calendar::name(task.lane).to_string();
            if !task.lane.undated() {
                label.push_str(&format!(" · {}", task.date.read(cx).value()));
            }
            let project = match (task.target, self.page) {
                (TaskTarget::New(Some(id)), _) => self.item(id).project,
                (_, Page::Project(id)) => Some(id),
                _ => None,
            };
            if let Some(id) = project
                && !self.project_name(id).is_empty()
            {
                label.push_str(&format!(" · {}", self.project_name(id)));
            }
            return div().flex().child(
                div()
                    .id("expand")
                    .cursor_pointer()
                    .rounded_md()
                    .bg(p.wash)
                    .p_2()
                    .text_xs()
                    .text_color(p.accent)
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .child("Plan… ▾")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(Panel::Task(task)) = &mut this.panel {
                            task.expanded = true;
                            cx.notify()
                        }
                    })),
            );
        }

        let clears_schedule = matches!(task.target, TaskTarget::Edit(id)
            if task.lane != Horizon::Today && self.item(id).schedule != Schedule::default());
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
                        cx.notify()
                    }
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_xs().text_color(p.muted).child("Plan for"))
            .child(div().flex().flex_wrap().gap_1().children(choices))
            .when(!task.lane.undated(), |s| {
                s.child(self.date_editor(task, p, cx)).child(self.picker(
                    planning::parse_date(&task.date.read(cx).value(), today_date()),
                    false,
                    p,
                    cx,
                ))
            })
            .when(clears_schedule, |s| {
                s.child(
                    div()
                        .text_xs()
                        .text_color(p.accent)
                        .child("Moving off a day clears the time and repeat rule."),
                )
            })
            .when(task.lane == Horizon::Today, |s| {
                s.child(self.schedule_editor(task, p, cx))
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
            Some(Panel::Field(Field::Rename(id), _)) => {
                let item = self.item(*id);
                self.write(
                    Change::Edit(*id, value, item.placement(today_date()), item.schedule),
                    cx,
                )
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
        let Some(Panel::Task(task)) = &self.panel else {
            return;
        };
        let date = if task.lane.undated() {
            today_date()
        } else {
            let Some(date) = planning::parse_date(&task.date.read(cx).value(), today_date()) else {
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
                self.error = Some("Enter a time range like 09:00-10:30 or leave it blank.".into());
                cx.notify();
                return;
            };
            schedule.repeat = task.repeat;
            schedule.block = block;
        }
        match task.target {
            TaskTarget::New(parent) => self.create_task(title, place, parent, schedule, cx),
            TaskTarget::Edit(id) => self.write(self.item(id).edit(title, place, schedule), cx),
        }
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
            board.open_task(TaskTarget::New(None), place, Some((540, 600)), at, w, cx);
            let Some(Panel::Task(task)) = &mut board.panel else {
                panic!()
            };
            assert!(task.expanded);
            task.title
                .update(cx, |field, cx| field.set_value("draft", w, cx));
            task.repeat = Repeat::Weekly;
            board.edit_field(Field::Rename(id), at, w, cx);
            let Some(Panel::Field(_, field)) = &board.panel else {
                panic!()
            };
            assert_eq!(field.read(cx).value().as_ref(), title);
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
            assert!(!task.expanded);
        })
        .unwrap();
    app.quit();
    std::fs::remove_dir_all(root).unwrap();
}
