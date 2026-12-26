use super::*;

const CLOCK_ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9.5"/><path d="M12 6.5V12l4 2"/></svg>"#;

impl Board {
    pub(in crate::board) fn plan_mut(&mut self) -> Option<&mut Plan> {
        if self.busy() {
            return None;
        }
        match &mut self.editors.panel {
            Some(Panel::When(_, plan) | Panel::Task(TaskEditor { plan, .. })) => Some(plan),
            _ => None,
        }
    }

    pub(in crate::board) fn task_plan(
        &self,
        task: &TaskEditor,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let project = match (task.parent, self.page) {
            (Some(id), _) => self.item(id).project,
            (_, Page::Project(id)) => Some(id),
            _ => None,
        };
        self.plan_editor(&task.plan, false, p, cx).when_some(
            project.filter(|id| !self.project_name(*id).is_empty()),
            |s, id| {
                s.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_1()
                        .text_detail()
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

    pub(super) fn toggle_section(
        &mut self,
        section: Section,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        // The open row is where a date is typed, also for a task with none yet.
        let field = (section == Section::Date && open && plan.typable()).then(|| {
            self.when_field(plan, p, cx)
                // A click in the field must not close the row around it.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        });
        ui::row_with_field(label, label, value, symbol, p, open, field)
            .track_focus(&plan.rows[section as usize])
            // The wash marks the row that keys act on, also after a mouse press.
            .focus(move |s| {
                let s = s.bg(p.wash);
                if p.ring {
                    ui::ring_style(s, p, ui::Ring::Inside)
                } else {
                    s
                }
            })
            .debug_selector(|| format!("schedule-{label}"))
            .on_click(cx.listener(move |b, _, w, cx| b.toggle_section(section, w, cx)))
    }

    pub(in crate::board) fn when_field(&self, plan: &Plan, p: Palette, cx: &App) -> Div {
        self.date_field(&plan.date, String::new(), true, p, cx)
            .w(px(if plan.extra_days > 0 { 210. } else { 130. }))
            .debug_selector(|| "schedule-date".into())
    }

    /// `row_outside` leaves out the When row, which task details already show.
    pub(in crate::board) fn plan_editor(
        &self,
        plan: &Plan,
        row_outside: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let date = plan.day(cx);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .when(!row_outside, |s| {
                s.child(self.plan_row(plan, Section::Date, plan.label(cx), p, cx))
            })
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
