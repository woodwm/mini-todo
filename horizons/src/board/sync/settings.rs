//! The Sync section of Settings.
use super::*;

impl Board {
    pub(in crate::board) fn sync_available(&self) -> bool {
        self.demo && self.sync.dir.is_some()
    }

    pub(in crate::board) fn sync_settings(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let text = |text: &'static str| ui::readable(div().text_color(p.muted), text, text);
        let row = || div().flex().flex_wrap().gap_2().items_center();
        let section = div().flex().flex_col().gap_2().child(text(
            "Experimental, for demo profiles. Keeps a full copy of this planner on your own server and your other devices. Bearing works the same when the server is off.",
        ));
        if let Status::Confirm(..) = self.sync.status {
            let warning = "The server already has a planner. It replaces the tasks, boards, period notes and Trash in this profile, and clears Undo history. A safety copy is made first.";
            return section
                .child(ui::heading(
                    div().font_weight(FontWeight::SEMIBOLD),
                    "sync-question",
                    "Use the planner on the server?",
                    3,
                ))
                .child(div().text_color(p.muted).child(warning))
                .child(
                    row()
                        .child(
                            ui::danger("sync-replace", "Replace this planner", p)
                                .aria_description(warning)
                                .debug_selector(|| "sync-replace".into())
                                .on_click(cx.listener(|b, _, _, cx| {
                                    match std::mem::take(&mut b.sync.status) {
                                        Status::Confirm(connection, offer) => {
                                            b.error = None;
                                            b.replace_from_sync(connection, *offer, cx)
                                        }
                                        other => b.sync.status = other,
                                    }
                                })),
                        )
                        .child(
                            ui::secondary("sync-cancel", "Cancel", p)
                                .aria_label("Cancel replacing this planner")
                                .debug_selector(|| "sync-cancel".into())
                                .on_click(cx.listener(|b, _, _, cx| b.cancel_sync(cx))),
                        ),
                );
        }
        let Some(connection) = &self.sync.connection else {
            return section.child(self.sync_form(p, cx));
        };
        let (status, trouble) = self.sync_status();
        let actions = match self.sync.status {
            Status::Restored => row()
                .child(
                    ui::primary("sync-catch-up", "Bring it up to date", p)
                        .aria_label("Bring the restored backup up to date")
                        .debug_selector(|| "sync-catch-up".into())
                        .on_click(cx.listener(|b, _, _, cx| b.rejoin_sync(Restore::CatchUp, cx))),
                )
                .child(
                    ui::secondary("sync-everywhere", "Use the backup everywhere", p)
                        .debug_selector(|| "sync-everywhere".into())
                        .bg(p.wash)
                        .on_click(
                            cx.listener(|b, _, _, cx| b.rejoin_sync(Restore::UseEverywhere, cx)),
                        ),
                ),
            Status::Unknown => {
                let connection = connection.clone();
                row().child(
                    ui::primary("sync-again", "Connect again", p)
                        .aria_label("Connect to the sync server again")
                        .debug_selector(|| "sync-again".into())
                        .on_click(
                            cx.listener(move |b, _, _, cx| b.connect_sync(connection.clone(), cx)),
                        ),
                )
            }
            _ => row().child(
                ui::secondary("sync-now", "Sync now", p)
                    .debug_selector(|| "sync-now".into())
                    .bg(p.wash)
                    .on_click(cx.listener(|b, _, _, cx| b.sync_now(cx))),
            ),
        };
        section
            .child(ui::readable(
                div(),
                "sync-connected",
                format!("Connected to {}", connection.name()),
            ))
            .child(
                ui::readable(
                    div()
                        .debug_selector(|| "sync-status".into())
                        .text_color(if trouble { ui::red(p) } else { p.muted }),
                    "sync-status-text",
                    status,
                )
                .role(Role::Status),
            )
            .child(
                actions.child(
                    ui::secondary("sync-off", "Turn off sync", p)
                        .debug_selector(|| "sync-off".into())
                        .on_click(cx.listener(|b, _, _, cx| b.turn_off_sync(cx))),
                ),
            )
    }

    /// One sentence, and whether it needs attention.
    pub(super) fn sync_status(&self) -> (String, bool) {
        let text = match &self.sync.status {
            Status::Synced(at) => {
                return (
                    format!("Synced at {}", history::change_time(*at, today_date())),
                    false,
                );
            }
            Status::New | Status::Confirm(..) => return ("Syncing…".into(), false),
            Status::Waiting => {
                return (
                    "Changes from another device are waiting until you finish editing.".into(),
                    false,
                );
            }
            Status::Offline => {
                return (
                    "Cannot reach the server. Your changes are saved here and will sync later."
                        .into(),
                    false,
                );
            }
            Status::Restored => {
                "You restored a backup, so sync is paused. Bring the backup up to date with your other devices, or make them match it."
            }
            Status::Unknown => {
                "The restored backup is from before sync was set up, so sync is paused. Connect again to continue."
            }
            Status::Failed(error) => error,
        };
        (text.to_owned(), true)
    }

    fn sync_form(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let Some(form) = &self.sync.form else {
            return div().flex().child(
                ui::secondary("sync-set-up", "Set up sync", p)
                    .debug_selector(|| "sync-set-up".into())
                    .text_color(p.accent)
                    .bg(p.wash)
                    .on_click(cx.listener(|b, _, w, cx| b.open_sync_form(w, cx))),
            );
        };
        let busy = self.sync.working;
        let field = |label: &'static str, input: &Entity<InputState>| {
            // The group names the text field inside it.
            div()
                .id(label)
                .role(Role::Group)
                .aria_label(label)
                .flex()
                .flex_col()
                .gap_1()
                .max_w(px(420.))
                .child(label)
                .child(ui::field(input, busy, p))
        };
        let key_hint = "On the server, run bearing-server with --show-key to see its key.";
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(field("Server address", &form.address))
            .child(field("Key", &form.key).aria_description(key_hint))
            .child(div().text_color(p.muted).child(key_hint))
            .when_some(form.error.clone(), |s, error| {
                let line = div()
                    .debug_selector(|| "sync-error".into())
                    .text_color(ui::red(p));
                s.child(ui::readable(line, "sync-error", error))
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        ui::primary(
                            "sync-connect",
                            if busy { "Connecting…" } else { "Connect" },
                            p,
                        )
                        .aria_label(if busy {
                            "Connecting to the sync server…"
                        } else {
                            "Connect to the sync server"
                        })
                        .debug_selector(|| "sync-connect".into())
                        .on_click(cx.listener(|b, _, _, cx| b.submit_sync_form(cx))),
                    )
                    .child(
                        ui::secondary("sync-cancel", "Cancel", p)
                            .aria_label("Cancel sync setup")
                            .debug_selector(|| "sync-cancel".into())
                            .on_click(cx.listener(|b, _, _, cx| b.cancel_sync(cx))),
                    ),
            )
    }

    pub(super) fn open_sync_form(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let address =
            cx.new(|cx| InputState::new(w, cx).placeholder("https://bearing.example.com"));
        let key = cx.new(|cx| InputState::new(w, cx).masked(true));
        for input in [&address, &key] {
            cx.subscribe_in(input, w, |b, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    b.submit_sync_form(cx);
                }
            })
            .detach();
        }
        address.focus_handle(cx).focus(w, cx);
        self.sync.form = Some(Form {
            address,
            key,
            error: None,
        });
        cx.notify();
    }

    pub(super) fn submit_sync_form(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &mut self.sync.form else {
            return;
        };
        form.error = None;
        let (address, key) = (form.address.read(cx).value(), form.key.read(cx).value());
        match Connection::parse(&address, &key) {
            Ok(connection) => self.connect_sync(connection, cx),
            Err(error) => {
                form.error = Some(error.into());
                cx.notify();
            }
        }
    }

    /// Leave the form or the question. A connection that was there stays.
    fn cancel_sync(&mut self, cx: &mut Context<Self>) {
        self.sync.epoch += 1;
        self.sync.form = None;
        self.sync.status = if self.sync.connection.is_some() {
            Status::Unknown
        } else {
            Status::New
        };
        cx.notify();
    }
}
