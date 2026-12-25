use super::*;
use crate::report::Operation;
use capture::Finish;

// Compute these against the pre-save view. Apply them only after SQLite commits.
struct SaveEffects {
    created: Option<Placement>,
    appended: Option<Placement>,
    moved: Option<i64>,
    capture: Option<(drafts::CaptureKey, String)>,
    keep_panel: bool,
    deadline: Option<i64>,
    deleted_index: Option<usize>,
    reordered: Option<i64>,
    inspect: Option<i64>,
    new_board: Option<i64>,
    outcome: Option<announce::Outcome>,
}

impl Board {
    pub(super) fn write(&mut self, change: Change, cx: &mut Context<Self>) {
        if let Some(change) =
            self.flush_with(cx, change, |b, _, cx, change| b.submit(change, None, cx))
        {
            self.submit(change, None, cx);
        }
    }

    pub(super) fn write_then(
        &mut self,
        change: Change,
        complete: flush::Continuation,
        cx: &mut Context<Self>,
    ) {
        let submit = |b: &mut Self, (change, complete), cx: &mut Context<Self>| {
            let command = PreparedCommand::new(change, &b.items, &b.projects, today_date());
            b.dispatch_after(command, None, Some(complete), cx);
        };
        if let Some(pending) = self.flush_with(cx, (change, complete), move |b, _, cx, pending| {
            submit(b, pending, cx)
        }) {
            submit(self, pending, cx);
        }
    }

    pub(super) fn submit(
        &mut self,
        change: Change,
        on_capture: Option<Finish>,
        cx: &mut Context<Self>,
    ) {
        let command = PreparedCommand::new(change, &self.items, &self.projects, today_date());
        self.dispatch(command, on_capture, cx);
    }

    pub(super) fn undo_last(&mut self, cx: &mut Context<Self>) {
        if !self.busy()
            && matches!(self.editors.panel, None | Some(Panel::Choose(_)))
            && let Some(command) = self.commands.undo()
        {
            self.dispatch(command, None, cx);
        }
    }

    pub(super) fn dispatch(
        &mut self,
        command: PreparedCommand,
        on_capture: Option<Finish>,
        cx: &mut Context<Self>,
    ) {
        self.dispatch_after(command, on_capture, None, cx);
    }

    fn dispatch_after(
        &mut self,
        command: PreparedCommand,
        on_capture: Option<Finish>,
        complete: Option<flush::Continuation>,
        cx: &mut Context<Self>,
    ) {
        let mut effects = self.save_effects(&command, cx);
        effects.outcome = self.outcome(&command);
        // A range undo may contain several edits of the same period.
        let changes = match command.change() {
            Change::Batch(changes) => changes.as_slice(),
            single => std::slice::from_ref(single),
        };
        let notes: Vec<_> = changes
            .iter()
            .filter_map(|change| match change {
                Change::PeriodNote(place, _, text) => Some((place.period_start(), text.clone())),
                _ => None,
            })
            .collect();
        self.operations.start();
        if on_capture.is_none() {
            self.error = None;
        }
        let db = self.db.clone();
        let job = cx
            .background_executor()
            .spawn(async move { db.execute(command) });
        let window = self.window;
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let saved = result.is_ok();
            let updated = this.update(cx, |this, cx| {
                this.operations.finish();
                match result {
                    Ok(committed) => {
                        this.commands.apply_at(
                            committed,
                            local_time(),
                            &mut this.items,
                            &mut this.projects,
                        );
                        for (place, text) in notes {
                            if text.is_empty() {
                                this.period_notes.remove(&place);
                            } else {
                                this.period_notes.insert(place, text);
                            }
                        }
                        // Quick Capture can append a change while the picker is open.
                        if matches!(this.editors.panel, Some(Panel::UndoHistory(_))) {
                            this.editors.panel = None;
                        }
                        this.after_save(effects, on_capture, cx);
                        this.reminder_items_changed(cx);
                    }
                    Err(err) => {
                        this.record_problem(Operation::Save, Some(err.kind()));
                        let message = format!("Save failed: {err}");
                        if let Some(finish) = on_capture {
                            finish(Some(&message), cx);
                        } else {
                            this.error = Some(message);
                        }
                    }
                }
                cx.notify()
            });
            if saved
                && updated.is_ok()
                && let Some(complete) = complete
            {
                let _ = window.update(cx, |_, w, cx| {
                    let _ = this.update(cx, |b, cx| complete(b, w, cx));
                });
            }
        })
        .detach();
        cx.notify()
    }

    fn save_effects(&self, command: &PreparedCommand, cx: &App) -> SaveEffects {
        let change = command.change();
        // Say where a task went when it leaves view, or leaves Backlog.
        let moved = match change {
            Change::Edit(id, _, place, _)
                if !command.is_undo()
                    // The open list marks the row and has its own Undo.
                    && !matches!(self.editors.panel, Some(Panel::Choose(_)))
                    && !place.matches(self.item(*id))
                    && (self.item(*id).in_backlog(today_date())
                        || self.page == Page::Horizons
                            && (place.lane == Horizon::Inbox
                                || place.lane.start(place.date)
                                    != place.lane.start(self.periods[place.lane as usize]))) =>
            {
                Some(*id)
            }
            _ => None,
        };
        let capture = match change {
            Change::Create {
                title,
                parent: None,
                ..
            } if self.editors.panel.is_none() => self
                .draft_submission(cx)
                .filter(|(_, text)| text.trim() == title),
            _ => None,
        };
        let keep_panel = match change {
            _ if matches!(self.editors.panel, Some(Panel::Choose(_))) => true,
            Change::Complete(..) => !matches!(self.editors.panel, Some(Panel::Menu(_))),
            Change::Priority(id, _) | Change::Deadline(id, _) => {
                matches!(&self.editors.panel, Some(Panel::Inspect(open, _)) if open == id)
            }
            _ => false,
        };
        let inspect = match change {
            Change::Create {
                parent: Some(parent),
                ..
            } => Some(*parent),
            Change::Link(id, _) | Change::Assign(id, _)
                if !command.is_undo() && self.editors.panel.is_some() =>
            {
                Some(*id)
            }
            _ => None,
        };
        let new_board = match change {
            Change::Project(id, Some(_)) => Some(*id),
            Change::Start(b, ..) if b.template.is_none() => Some(b.id),
            _ => None,
        };
        let deleted_index = match change {
            Change::Delete(id) if !command.is_undo() => {
                self.list_ids().iter().position(|row| row == id)
            }
            _ => None,
        };
        SaveEffects {
            created: match change {
                Change::Create {
                    place,
                    parent: None,
                    ..
                } if !command.is_undo() => Some(*place),
                _ => None,
            },
            // A task without a time goes to the end of its column.
            appended: match change {
                Change::Create {
                    place,
                    parent: None,
                    schedule,
                    ..
                } if !command.is_undo() && schedule.block.is_none() => Some(*place),
                _ => None,
            },
            moved,
            capture,
            keep_panel,
            deadline: match change {
                Change::Deadline(id, _) => Some(*id),
                _ => None,
            },
            deleted_index,
            reordered: match (change, self.selection.ids.as_slice()) {
                (Change::Order(ids), [id]) if ids.contains(id) => Some(*id),
                _ => None,
            },
            inspect,
            new_board,
            outcome: None,
        }
    }

    fn after_save(
        &mut self,
        effects: SaveEffects,
        on_capture: Option<Finish>,
        cx: &mut Context<Self>,
    ) {
        let SaveEffects {
            created,
            appended,
            moved,
            capture,
            keep_panel,
            deadline,
            deleted_index,
            reordered,
            inspect,
            new_board,
            outcome,
        } = effects;
        if let Some(id) = new_board {
            self.page = Page::Project(id)
        }
        self.ensure_valid_page();
        if on_capture.is_none()
            && let Some(place) = created
            && matches!(
                (self.page, place.lane),
                (Page::Week, Horizon::Week)
                    | (Page::Month, Horizon::Month)
                    | (Page::Year, Horizon::Year)
            )
            && place.lane.start(place.date) == place.lane.start(self.selected)
        {
            self.goal_scroll.scroll_to_bottom();
        }
        // Add sits below the column, so bring the new task into view.
        if on_capture.is_none()
            && self.page == Page::Horizons
            && let Some(place) = appended
            && self
                .periods
                .get(place.lane as usize)
                .is_some_and(|&shown| place.lane.start(place.date) == place.lane.start(shown))
        {
            self.selection.lanes[place.lane as usize].scroll_to_bottom();
        }

        if on_capture.is_none()
            && let Some((key, text)) = capture
        {
            self.drafts.saved(key, text);
        }
        self.move_notice = moved.map(|id| {
            let timer = cx
                .background_executor()
                .timer(std::time::Duration::from_secs(6));
            (
                id,
                cx.spawn(async move |this, cx| {
                    timer.await;
                    let _ = this.update(cx, |b, cx| {
                        b.move_notice = None;
                        cx.notify()
                    });
                }),
            )
        });
        if on_capture.is_none() {
            self.selection.ids.clear();
            if let Some(id) = reordered {
                self.selection.ids.push(id);
                self.selection.reveal.set(Some(id));
            } else if let Some(index) = deleted_index {
                let rows = self.list_ids();
                if let Some(&next) = rows.get(index).or_else(|| rows.last()) {
                    self.selection.ids.push(next);
                    self.selection.reveal.set(Some(next));
                }
            }
        }
        if self.page == Page::Trash {
            self.refresh_tools(cx);
        }
        if let Some((id, _)) = &self.editors.full
            && !self.items.iter().any(|i| i.id == *id)
        {
            self.editors.full = None;
        }
        if let Some(Panel::Inspect(id, _)) = &self.editors.inspector
            && !self.items.iter().any(|i| i.id == *id)
        {
            self.editors.inspector = None;
        }
        if let Some(finish) = on_capture {
            finish(None, cx);
        } else if !keep_panel {
            self.editors.panel = inspect.map(|id| Panel::Inspect(id, None));
        }
        if let Some(id) = deadline {
            self.refresh_deadline(id);
        }
        if let Some(id) = moved {
            self.announce(
                format!("Moved to {}", self.moved_label(id, today_date())),
                cx,
            );
        } else if let Some(outcome) = outcome {
            self.announce_outcome(outcome, cx);
        }
    }

    pub(super) fn view_moved(&mut self, id: i64, cx: &mut Context<Self>) {
        let item = self.item(id);
        if item.lane == Horizon::Inbox {
            self.page = Page::Inbox;
        } else if let Some(date) = item.period {
            let lane = item.lane;
            self.periods[lane as usize] = date;
            self.reveal_lane(lane);
        }
        self.move_notice = None;
        self.open(Panel::Inspect(id, None), self.position, cx)
    }
}
