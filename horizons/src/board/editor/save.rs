use super::*;

impl Board {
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

    pub(in crate::board) fn save(&mut self, cx: &mut Context<Self>) {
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
