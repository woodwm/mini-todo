use super::*;
use settings::setting_switch;

const LEADS: [(u16, &str); 7] = [
    (0, "At time"),
    (5, "5 min"),
    (10, "10 min"),
    (15, "15 min"),
    (30, "30 min"),
    (60, "1 hour"),
    (1440, "1 day"),
];
const BELL: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 8a6 6 0 0 0-12 0c0 7-3 7-3 9h18c0-2-3-2-3-9M10 21a3 3 0 0 0 4 0"/></svg>"#;

#[derive(Default)]
pub(super) struct Controls {
    editing: Option<(i64, Entity<InputState>)>,
    error: Option<&'static str>,
}

fn choices() -> Div {
    div().flex().flex_wrap().items_center().gap_1()
}

fn option(
    id: impl Into<ElementId>,
    label: &'static str,
    active: bool,
    p: Palette,
) -> Stateful<Div> {
    ui::secondary(id, label, p)
        .text_detail()
        .bg(p.wash)
        .aria_toggled(if active {
            Toggled::True
        } else {
            Toggled::False
        })
        .when(active, |s| {
            ui::focus_ring(s, p, ui::Ring::Outside)
                .bg(p.accent)
                .text_color(p.paper)
        })
}

fn custom_time(input: &str, now: i64) -> Result<i64, &'static str> {
    let local = chrono::NaiveDateTime::parse_from_str(input.trim(), "%Y-%m-%d %H:%M")
        .map_err(|_| "Use YYYY-MM-DD HH:MM in local time.")?;
    let at = local
        .and_local_timezone(Local)
        .single()
        .ok_or("Choose an unambiguous local time.")?
        .timestamp();
    if at <= now {
        return Err("Choose a future time.");
    }
    Ok(at)
}

fn toggle_lead(leads: Option<&[u16]>, lead: u16) -> Vec<u16> {
    let mut leads = leads.unwrap_or_default().to_vec();
    if leads.contains(&lead) {
        leads.retain(|v| *v != lead);
    } else {
        leads.push(lead);
    }
    leads
}

impl Board {
    pub(super) fn reminder_preferences(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let rules = &self.reminders.rules;
        let mut section = div()
            .flex()
            .flex_col()
            .gap_2()
            .items_start()
            .child(
                setting_switch("enable-reminders", "Enable notifications", rules.enabled, p)
                    .when(!rules.enabled, |s| {
                        s.aria_description("Get reminders for scheduled tasks and deadlines.")
                    })
                    .on_click(
                        cx.listener(|b, _, _, cx| b.edit_reminders(|r| r.enabled = !r.enabled, cx)),
                    ),
            )
            .when_some(self.reminders.message.clone(), |s, message| {
                s.child(ui::readable(div(), "reminder-message", message).role(Role::Status))
            });
        if !rules.enabled {
            return section.child(
                div()
                    .text_color(p.muted)
                    .child("Get reminders for scheduled tasks and deadlines."),
            );
        }
        if self.demo {
            section = section.child(ui::readable(
                div(),
                "demo-delivery",
                "The demo uses Bearing cards while the app is running.",
            ));
        } else {
            section = section.child(
                choices()
                    .child(ui::readable(div(), "delivery", "Delivery"))
                    .children(
                        [(true, "System notifications"), (false, "Bearing cards")].map(
                            |(system, label)| {
                                option(label, label, rules.system == system, p)
                                    .aria_label(format!("Delivery · {label}"))
                                    .on_click(cx.listener(move |b, _, _, cx| {
                                        b.edit_reminders(|r| r.system = system, cx)
                                    }))
                            },
                        ),
                    ),
            );
            if rules.system {
                let status = self.notification_status();
                section = section.child(
                    choices()
                        .child(
                            ui::readable(
                                div(),
                                "notification-status",
                                format!("System notifications · {status}"),
                            )
                            .role(Role::Status),
                        )
                        .when(status == "Not requested", |s| {
                            s.child(
                                ui::secondary("allow-notifications", "Allow notifications", p)
                                    .on_click(
                                        cx.listener(|b, _, _, cx| b.request_notifications(cx)),
                                    ),
                            )
                        })
                        .when(status == "Denied", |s| {
                            s.child(
                                ui::secondary("notification-settings", "Open system settings", p)
                                    .aria_label("Open notification system settings")
                                    .on_click(
                                        cx.listener(|b, _, _, cx| b.notification_settings(cx)),
                                    ),
                            )
                        }),
                );
                if matches!(status, "Denied" | "Unavailable" | "Not requested") {
                    section = section.child(ui::readable(
                        div().text_color(p.muted),
                        "notification-fallback",
                        "Bearing cards will appear while the app is running until system notifications are available.",
                    ));
                }
            } else {
                section = section.child(ui::readable(
                    div().text_color(p.muted),
                    "cards-delivery",
                    "Bearing cards appear while the app is running.",
                ));
            }
        }
        section
            .child(
                choices()
                    .child(
                        setting_switch("reminder-sound", "Play sound", rules.sound, p).on_click(
                            cx.listener(|b, _, _, cx| b.edit_reminders(|r| r.sound = !r.sound, cx)),
                        ),
                    )
                    .child(
                        setting_switch(
                            "reminder-recover",
                            "Recover missed reminders",
                            rules.recover,
                            p,
                        )
                        .on_click(cx.listener(|b, _, _, cx| {
                            b.edit_reminders(|r| r.recover = !r.recover, cx)
                        })),
                    ),
            )
            .child(ui::readable(
                div(),
                "default-lead",
                "Default reminder before a timed task",
            ))
            .child(
                choices()
                    .child(
                        option("lead-off", "Off", rules.default_lead.is_none(), p)
                            .aria_label("Default reminder · Off")
                            .on_click(cx.listener(|b, _, _, cx| {
                                b.edit_reminders(|r| r.default_lead = None, cx)
                            })),
                    )
                    .children(LEADS.map(|(lead, label)| {
                        option(
                            ("lead", lead as usize),
                            label,
                            rules.default_lead == Some(lead),
                            p,
                        )
                        .aria_label(format!("Default reminder · {label}"))
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.edit_reminders(|r| r.default_lead = Some(lead), cx)
                        }))
                    })),
            )
            .child(ui::readable(
                div(),
                "deadline-time",
                "Deadline reminder time",
            ))
            .child(
                choices().children(
                    [
                        (None, "Off"),
                        (Some(8), "8 am"),
                        (Some(9), "9 am"),
                        (Some(12), "Noon"),
                        (Some(17), "5 pm"),
                        (Some(20), "8 pm"),
                    ]
                    .map(|(hour, label)| {
                        option(
                            ("deadline-hour", hour.unwrap_or(0) as usize),
                            label,
                            rules.deadline_hour == hour,
                            p,
                        )
                        .aria_label(format!("Deadline reminder time · {label}"))
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.edit_reminders(|r| r.deadline_hour = hour, cx)
                        }))
                    }),
                ),
            )
            .child(
                ui::secondary("test-notification", "Send test notification", p)
                    .bg(p.wash)
                    .on_click(cx.listener(|b, _, _, cx| b.test_notification(cx))),
            )
    }

    fn apply_custom_time(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some((task, field)) = &self.reminders.controls.editing else {
            return;
        };
        if id != *task {
            return;
        }
        match custom_time(&field.read(cx).value(), Local::now().timestamp()) {
            Ok(at) => {
                self.reminders.controls.error = None;
                self.edit_reminders(|r| r.set_custom(id, Some(at)), cx);
            }
            Err(message) => {
                self.reminders.controls.error = Some(message);
                cx.notify();
            }
        }
    }

    pub(super) fn reminder_row(&self, item: &Item, p: Palette, cx: &mut Context<Self>) -> Div {
        let id = item.id;
        let rules = &self.reminders.rules;
        let leads = rules.leads(id);
        let custom = rules
            .custom(id)
            .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
            .map(|dt| {
                dt.with_timezone(&Local)
                    .format("%Y-%m-%d %H:%M")
                    .to_string()
            });
        let value = match leads {
            None => "Default".to_string(),
            Some([]) => "Off".into(),
            Some([0]) => "At time".into(),
            Some([1440]) => "1 day before".into(),
            Some([one]) => format!("{one} min before"),
            Some(many) => format!("{} times", many.len()),
        };
        let value = if !rules.enabled {
            "Disabled".to_string()
        } else if custom.is_some() {
            if leads == Some(&[]) {
                "Custom".into()
            } else {
                format!("{value} + custom")
            }
        } else {
            value
        };
        let field = self
            .reminders
            .controls
            .editing
            .as_ref()
            .filter(|(task, _)| *task == id);
        let initial = custom.clone().unwrap_or_default();
        let row = ui::row_expanded(
            "task-reminders",
            "Reminder",
            value,
            svg()
                .data(BELL)
                .size(px(16.))
                .text_color(p.muted)
                .flex_shrink_0(),
            p,
            field.is_some(),
        )
        .aria_expanded(field.is_some())
        .debug_selector(|| "task-reminders".into())
        .on_click(cx.listener(move |b, _, w, cx| {
            let controls = &mut b.reminders.controls;
            controls.error = None;
            if controls
                .editing
                .as_ref()
                .is_some_and(|(task, _)| *task == id)
            {
                controls.editing = None;
            } else {
                let input = cx.new(|cx| {
                    InputState::new(w, cx)
                        .placeholder("YYYY-MM-DD HH:MM")
                        .default_value(initial.clone())
                });
                cx.subscribe_in(&input, w, move |b, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        b.apply_custom_time(id, cx);
                    }
                })
                .detach();
                controls.editing = Some((id, input));
            }
            cx.notify();
        }));
        let section = div().flex().flex_col().gap_1().text_detail().child(row);
        let Some((_, field)) = field else {
            return section;
        };
        if !rules.enabled {
            return section.child(ui::readable(
                div(),
                "reminders-off",
                "Turn on notifications in Settings to use reminders.",
            ));
        }
        let hint = if item.schedule.block.is_some() {
            "Choose one or more times before the task starts."
        } else if item.deadline.is_some() && rules.deadline_hour.is_some() {
            "Choose times before the deadline reminder."
        } else {
            "Set a task time or enable deadline reminders to use these offsets."
        };
        section
            .child(ui::readable(
                div().text_color(p.muted),
                "reminder-hint",
                hint,
            ))
            .child(
                choices()
                    .child(
                        option("task-default", "Default", leads.is_none(), p)
                            .aria_label("Task reminder · Default")
                            .on_click(cx.listener(move |b, _, _, cx| {
                                b.edit_reminders(|r| r.set_leads(id, None), cx)
                            })),
                    )
                    .child(
                        option("task-off", "Off", leads == Some(&[]), p)
                            .aria_label("Task reminder · Off")
                            .on_click(cx.listener(move |b, _, _, cx| {
                                b.edit_reminders(|r| r.set_leads(id, Some(vec![])), cx)
                            })),
                    )
                    .children(LEADS.map(|(lead, label)| {
                        option(
                            ("task-lead", lead as usize),
                            label,
                            leads.is_some_and(|l| l.contains(&lead)),
                            p,
                        )
                        .aria_label(format!("Task reminder · {label}"))
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.edit_reminders(
                                |r| {
                                    let values = toggle_lead(r.leads(id), lead);
                                    r.set_leads(id, Some(values));
                                },
                                cx,
                            )
                        }))
                    })),
            )
            .child(ui::readable(
                div(),
                "additional-reminder",
                "Additional reminder · local time",
            ))
            .child(ui::named_field(
                field,
                "Additional reminder date and time",
                self.busy(),
                p,
            ))
            .child(
                choices()
                    .child(
                        ui::secondary("set-reminder", "Set time", p)
                            .aria_label("Set additional reminder time")
                            .debug_selector(|| "set-reminder".into())
                            .bg(p.wash)
                            .on_click(cx.listener(move |b, _, _, cx| b.apply_custom_time(id, cx))),
                    )
                    .when_some(custom, |s, time| {
                        s.child(ui::readable(div(), "custom-time", time)).child(
                            ui::secondary("remove-reminder", "Remove", p)
                                .aria_label("Remove additional reminder")
                                .on_click(cx.listener(move |b, _, w, cx| {
                                    b.reminders.controls.error = None;
                                    if let Some((_, field)) = &b.reminders.controls.editing {
                                        field.update(cx, |field, cx| field.set_value("", w, cx));
                                    }
                                    b.edit_reminders(|r| r.set_custom(id, None), cx);
                                })),
                        )
                    }),
            )
            .when_some(self.reminders.controls.error, |s, text| {
                let line = div().text_color(p.accent);
                s.child(ui::readable(line, "reminder-error", text).role(Role::Status))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{custom_time, toggle_lead};
    #[test]
    fn multiple_offsets_are_independently_toggleable() {
        let first = toggle_lead(None, 10);
        let second = toggle_lead(Some(&first), 30);
        assert_eq!(second, [10, 30]);
        assert_eq!(toggle_lead(Some(&second), 10), [30]);
    }
    #[test]
    fn custom_reminder_requires_a_future_local_time() {
        assert!(custom_time("2035-01-04 14:30", 0).is_ok());
        assert!(custom_time("2035-01-04 14:30", i64::MAX).is_err());
        assert!(custom_time("2027-02-30 10:00", 0).is_err());
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn task_reminders_expand_and_render_on_a_narrow_window() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let items = db.load().unwrap();
    let id = items[0].id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, vec![], false, w, cx));
    cx.simulate_resize(size(px(480.), px(850.)));
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.reminders.rules.enabled = true;
            b.open(Panel::Inspect(id, None), point(px(70.), px(80.)), cx);
        });
        w.draw(cx).clear(cx);
    });
    let row = cx.debug_bounds("task-reminders").unwrap();
    cx.simulate_click(row.center(), Modifiers::default());
    cx.update(|w, cx| {
        w.draw(cx).clear(cx);
        assert_eq!(
            board
                .read(cx)
                .reminders
                .controls
                .editing
                .as_ref()
                .unwrap()
                .0,
            id
        );
    });
    let bounds = cx.debug_bounds("set-reminder").unwrap();
    assert!(bounds.right() <= px(480.) && bounds.left() >= px(0.));
}
