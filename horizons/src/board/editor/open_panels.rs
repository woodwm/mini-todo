use super::*;

impl Board {
    pub(in crate::board) fn search(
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

    pub(in crate::board) fn new_board(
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

    pub(in crate::board) fn edit_field(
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
                "e.g. 15 jan",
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

    pub(in crate::board) fn add_at(
        &mut self,
        place: Placement,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_task(None, place, None, Some(at), w, cx)
    }

    pub(in crate::board) fn add_child(&mut self, id: i64, w: &mut Window, cx: &mut Context<Self>) {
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

    pub(in crate::board) fn open_task(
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

    pub(in crate::board) fn open_when(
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
        // With a When row on screen in task details, the cursor goes straight into it.
        let field = (plan.typable() && self.has_when_row(id, w)).then(|| plan.date.clone());

        self.open(Panel::When(id, plan), at, cx);
        self.focus.focus(w, cx);
        if let Some(field) = field {
            field.update(cx, |field, cx| field.focus(w, cx));
        }
    }

    /// Whether the open When picker hangs from the row in task details.
    pub(in crate::board) fn when_row_outside(&self, w: &Window) -> bool {
        matches!(self.editors.panel(), Some(Panel::When(..))) && self.detail_picker(w).is_some()
    }

    /// A press on that row, or Return, brings the calendar back and keeps the draft.
    pub(in crate::board) fn edit_when(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(plan) = self.plan_mut() {
            if plan.section != Some(Section::Date) {
                plan.collapse();
                plan.section = Some(Section::Date);
            }
            if plan.typable() {
                plan.date.update(cx, |field, cx| field.focus(w, cx));
            } else {
                plan.focus_date_row(w, cx);
            }
            self.editors.picker = None;
            cx.notify();
        }
    }

    pub(in crate::board) fn cancel_plan(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.editors.close_panel();
        self.error = None;
        self.editors.picker = None;
        self.focus.focus(w, cx);
        cx.notify()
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
            let Some(Panel::Task(task)) = board.editors.panel() else {
                panic!()
            };
            assert_eq!(task.plan.read(cx).unwrap().1.block, Some((540, 600)));
            task.title
                .update(cx, |field, cx| field.set_value("draft", w, cx));
            board.editors.plan_mut().unwrap().repeat = Repeat::Weekly;
            board.open_when(id, at, w, cx);
            let Some(Panel::When(_, plan)) = board.editors.panel() else {
                panic!()
            };
            assert_eq!(
                plan.read(cx).unwrap().1.block,
                board.item(id).schedule.block
            );
            board.edit_field(Field::Deadline(id), at, w, cx);
            let Some(Panel::Field(_, field)) = board.editors.panel() else {
                panic!()
            };
            assert!(field.read(cx).value().is_empty());
            board.add_at(place, at, w, cx);
            let Some(Panel::Task(task)) = board.editors.panel() else {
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
            let Some(Panel::Task(task)) = board.editors.panel() else {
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
            let Some(Panel::Task(task)) = board.editors.panel() else {
                panic!()
            };
            assert_eq!(task.plan.section, Some(Section::Time));
            assert_eq!(task.plan.date.read(cx).value().as_ref(), "tomorrow");
        })
        .unwrap();
    app.quit();
}
