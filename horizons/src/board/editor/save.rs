use super::*;

impl Board {
    fn apply_plan(&mut self, cx: &mut Context<Self>) {
        let Some(Panel::When(id, plan)) = self.editors.panel() else {
            return;
        };
        let (place, schedule) = match plan.read(cx) {
            Ok(v) => v,
            Err(e) => return self.refuse_plan(e, cx),
        };
        let item = self.item(*id);
        if place.matches(item)
            && item.schedule.extra_days == schedule.extra_days
            && item.schedule.block == schedule.block
            && item.schedule.repeat == schedule.repeat
        {
            self.editors.close_panel();
            self.error = None;
            cx.notify();
        } else {
            self.write(item.edit(item.title.clone(), place, schedule), cx)
        }
    }

    /// Shows what is wrong with the plan. Unreadable text is explained by the date help
    /// alone, which then has the cursor.
    fn refuse_plan(&mut self, message: &'static str, cx: &mut Context<Self>) {
        let Some(plan) = self.plan_mut() else { return };
        plan.reveal_invalid(cx);
        let unreadable =
            (!plan.lane.undated() && plan.day(cx).is_none()).then(|| plan.date.clone());
        match unreadable {
            Some(field) => {
                self.error = None;
                self.date_refused(&field, cx);
            }
            None => self.error = Some(message.into()),
        }
        cx.notify();
    }

    pub(in crate::board) fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let value = match self.editors.panel() {
            Some(Panel::Field(_, field) | Panel::NewBoard(field, _)) => field,
            Some(Panel::When(..)) => return self.apply_plan(cx),
            Some(Panel::Task(task)) => &task.title,
            _ => return,
        }
        .read(cx)
        .value()
        .trim()
        .to_owned();
        if let Some(&Panel::Field(Field::Deadline(id), _)) = self.editors.panel() {
            match deadline_date(&value) {
                Ok(date) => self.write(Change::Deadline(id, date), cx),
                Err(message) => {
                    self.error = Some(message.to_string());
                    cx.notify();
                }
            }
            return;
        }
        if matches!(self.editors.panel(), Some(Panel::Task(_))) {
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
        match self.editors.panel() {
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
            .planner
            .projects()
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
        let Some(Panel::Task(task)) = self.editors.panel() else {
            return;
        };
        let (place, schedule) = match task.plan.read(cx) {
            Ok(v) => v,
            Err(e) => return self.refuse_plan(e, cx),
        };
        let parent = task.parent;
        self.create_task(title, place, parent, schedule, cx)
    }
}
