//! The page that shows a problem report before the user copies or saves it.
use super::*;
use crate::report::{
    Count, DataState, Log, NEW_ISSUE_URL, Operation, Reminding, Report, StartupView,
};
use bearing_core::{ErrorKind, WorkspaceError};
use settings::{Recovery, setting_switch};

const FILE_NAME: &str = "bearing-problem-report.txt";

pub(super) struct State {
    log: Option<Log>,
    open: Option<Open>,
}

struct Open {
    /// What the page shows, and exactly what Copy and Save write.
    text: String,
    message: Option<&'static str>,
    focus: FocusHandle,
    previous: Option<FocusHandle>,
    scroll: ScrollHandle,
}

impl State {
    pub(super) fn new(db: &Workspace) -> Self {
        Self {
            log: db.directory().ok().map(|dir| Log::in_dir(&dir)),
            open: None,
        }
    }

    /// For callers that hold another part of the board.
    pub(super) fn record(&self, operation: Operation, kind: Option<ErrorKind>) {
        if let Some(log) = &self.log {
            log.failure(operation, kind);
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.open.is_some()
    }
}

impl Board {
    /// Records that `operation` failed, if the user turned recording on.
    pub(crate) fn record_problem(&self, operation: Operation, kind: Option<ErrorKind>) {
        self.problem_report.record(operation, kind);
    }

    /// Records the error in `result`, if there is one, and passes it on.
    pub(super) fn noted<T>(
        &self,
        operation: Operation,
        result: Result<T, WorkspaceError>,
    ) -> Result<T, WorkspaceError> {
        result.inspect_err(|e| self.record_problem(operation, Some(e.kind())))
    }

    pub(super) fn problem_report_button(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        ui::secondary("report-problem", "Report a Problem…", p)
            .debug_selector(|| "report-problem".into())
            .text_color(p.accent)
            .on_click(cx.listener(|b, _, w, cx| b.open_problem_report(w, cx)))
    }

    pub(super) fn open_problem_report(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.problem_report.open.is_some() {
            return;
        }
        let previous = w.focused(cx);
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        self.selection.help = false;
        self.problem_report.open = Some(Open {
            text: self.problem_report_text(w, cx),
            message: None,
            focus,
            previous,
            scroll: ScrollHandle::new(),
        });
        cx.notify();
    }

    fn close_problem_report(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.problem_report.open.take() {
            open.previous
                .unwrap_or_else(|| self.focus.clone())
                .focus(w, cx);
            cx.notify();
        }
    }

    // Built from fixed values only. Never pass a name, a message or a path from the board.
    fn problem_report_text(&self, w: &Window, cx: &App) -> String {
        let recovery = self.operations.recovery();
        let log = self.problem_report.log.as_ref();
        let recording = log.is_some_and(Log::enabled);
        let report = Report {
            demo: self.demo,
            state: match recovery {
                None => DataState::Normal,
                Some(Recovery::Restore) => DataState::ReloadAfterRestore,
                Some(Recovery::External) => DataState::ReloadAfterExternalChange,
            },
            dark: theme::is_dark(w, cx),
            startup: match self.db.preference("startup").as_deref() {
                Some("Today" | "Day") => StartupView::Day,
                Some("Inbox") => StartupView::Backlog,
                _ => StartupView::Horizons,
            },
            daily_backups: self.db.preference("daily").as_deref() != Some("off"),
            automatic_updates: self.updates.prefs.automatic,
            reminders: match &self.reminders.rules {
                rules if !rules.enabled => Reminding::Off,
                rules if rules.system => Reminding::System,
                _ => Reminding::Cards,
            },
            calendar_events: self.external.visible,
            counts: recovery.is_none().then(|| {
                let boards = self
                    .planner
                    .projects()
                    .iter()
                    .filter(|p| !p.archived && p.template.is_none())
                    .count();
                (Count::from(self.planner.items().len()), Count::from(boards))
            }),
            recording,
            events: log
                .filter(|_| recording)
                .map(Log::events)
                .unwrap_or_default(),
        };
        report.to_string()
    }

    fn toggle_error_recording(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(log) = &self.problem_report.log else {
            return;
        };
        let enabled = log.enabled();
        let message = match log.set_enabled(!enabled) {
            Ok(()) if enabled => "Recording is off. The record was deleted.",
            Ok(()) => "Recording is on.",
            Err(_) if enabled => "Could not delete the record.",
            Err(_) => "Could not turn on recording.",
        };
        let text = self.problem_report_text(w, cx);
        if let Some(open) = &mut self.problem_report.open {
            open.text = text;
            open.message = Some(message);
        }
        cx.notify();
    }

    fn report_message(&mut self, message: &'static str, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.problem_report.open {
            open.message = Some(message);
            cx.notify();
        }
    }

    fn copy_problem_report(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &self.problem_report.open else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(open.text.clone()));
        self.report_message("Copied.", cx);
    }

    fn save_problem_report(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &self.problem_report.open else {
            return;
        };
        // Save what is on screen now, even if the page changes behind the dialog.
        let text = open.text.clone();
        let folder = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let choice = cx.prompt_for_new_path(&folder, Some(FILE_NAME));
        cx.spawn(async move |this, cx| {
            let message = match choice.await {
                Ok(Ok(Some(path))) => {
                    let write = cx
                        .background_executor()
                        .spawn(async move { std::fs::write(path, text) });
                    match write.await {
                        Ok(()) => "Saved.",
                        Err(_) => "Could not save the file.",
                    }
                }
                // Cancelled.
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(_)) => "Could not open the save window. Copy the report instead.",
            };
            let _ = this.update(cx, |b, cx| b.report_message(message, cx));
        })
        .detach();
    }

    fn problem_report_keys(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.problem_report.open else {
            return;
        };
        let key = &e.keystroke;
        if key.modifiers.platform || key.modifiers.control || key.modifiers.alt {
            return;
        }
        let page = open.scroll.bounds().size.height * 0.8;
        let scroll = |by: Pixels| {
            let offset = open.scroll.offset();
            let lowest = -open.scroll.max_offset().y;
            open.scroll
                .set_offset(point(offset.x, (offset.y + by).clamp(lowest, px(0.))));
        };
        match key.key.as_str() {
            "escape" => self.close_problem_report(w, cx),
            "tab" if key.modifiers.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            "up" => scroll(px(40.)),
            "down" => scroll(px(-40.)),
            "pageup" => scroll(page),
            "pagedown" => scroll(-page),
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn problem_report_page(
        &mut self,
        w: &mut Window,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(open) = &self.problem_report.open else {
            return div();
        };
        let log = self.problem_report.log.as_ref();
        let recording = log.is_some_and(Log::enabled);
        let actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                ui::primary("copy-report", "Copy report", p)
                    .debug_selector(|| "copy-report".into())
                    .on_click(cx.listener(|b, _, _, cx| b.copy_problem_report(cx))),
            )
            .child(
                ui::secondary("save-report", "Save to file…", p)
                    .aria_label("Save report to file…")
                    .debug_selector(|| "save-report".into())
                    .bg(p.wash)
                    .on_click(cx.listener(|b, _, _, cx| b.save_problem_report(cx))),
            )
            .child(
                ui::secondary("open-issue", "Open a GitHub issue ↗", p)
                    .aria_label("Open a GitHub issue in the browser")
                    .debug_selector(|| "open-issue".into())
                    .on_click(|_, _, cx| cx.open_url(NEW_ISSUE_URL)),
            )
            .child(div().flex_1())
            .child(
                ui::secondary("close-report", "Close", p)
                    .aria_label("Close problem report")
                    .debug_selector(|| "close-report".into())
                    .on_click(cx.listener(|b, _, w, cx| b.close_problem_report(w, cx))),
            );
        let recording_hint = "Keeps up to 50 error codes, crash locations and times in this \
             profile’s folder. Turning it off deletes them.";
        let page = div()
            .track_focus(&open.focus)
            .on_key_down(cx.listener(Self::problem_report_keys))
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .bg(p.paper)
            .text_color(p.ink)
            .text_body()
            .p_4()
            .child(
                div()
                    .w_full()
                    .max_w(px(720.))
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(ui::heading(
                        div().serif().text_heading(),
                        "report-heading",
                        "Report a Problem",
                        1,
                    ))
                    .child(ui::readable(
                        div(),
                        "report-help",
                        "Bearing does not send this report. Copy or save it, then add it to a \
                         GitHub issue if you like. Issues are public.",
                    ))
                    .when(log.is_some(), |s| {
                        s.child(
                            div().flex().child(
                                setting_switch(
                                    "record-errors",
                                    "Record recent errors",
                                    recording,
                                    p,
                                )
                                .aria_description(recording_hint)
                                .on_click(
                                    cx.listener(|b, _, w, cx| b.toggle_error_recording(w, cx)),
                                ),
                            ),
                        )
                        .child(
                            div()
                                .text_detail()
                                .text_color(p.muted)
                                .child(recording_hint),
                        )
                    })
                    .child(
                        div()
                            .id("report-text")
                            .debug_selector(|| "report-text".into())
                            .map(|el| {
                                ui::keyboard_control(el, p)
                                    .focus_visible(move |s| s.border_color(p.accent))
                            })
                            .role(Role::Group)
                            .aria_label("Report text")
                            .track_scroll(&open.scroll)
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p_3()
                            .border_1()
                            .border_color(p.line)
                            .rounded_md()
                            .bg(p.wash)
                            .text_detail()
                            .child(ui::readable(div(), "report-body", open.text.clone())),
                    )
                    .when_some(open.message, |s, message| {
                        let line = div().text_color(p.accent);
                        s.child(ui::readable(line, "report-message", message).role(Role::Status))
                    })
                    .child(actions),
            );
        // Without this the Windows title bar, and its window buttons, would be missing.
        #[cfg(windows_menu)]
        let page = self
            .with_windows_title(div().size_full().flex().flex_col(), p, w, cx)
            .child(page.flex_1().min_h_0());
        #[cfg(not(windows_menu))]
        let _ = w;
        page
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
mod tests;
