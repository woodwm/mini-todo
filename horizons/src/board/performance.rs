//! macOS demo preview only. One action per frame. These are GPUI callback
//! intervals, not GPU presentation timestamps. Never print task contents.
use super::*;
use std::time::Instant;

pub(crate) fn start(board: Entity<Board>, window: &Window) {
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |window, cx| {
            eprintln!("trace ready");
            if std::env::var("BEARING_TRACE").as_deref() == Ok("launch") {
                cx.quit();
            } else {
                switch(board, window, 0);
            }
        });
    });
}

fn switch(board: Entity<Board>, window: &Window, step: usize) {
    window.on_next_frame(move |window, cx| {
        let start = Instant::now();
        let name = board.update(cx, |b, cx| {
            let name = match step % 9 {
                0 => {
                    b.editors.panel = None;
                    b.page = Page::Inbox;
                    "inbox"
                }
                1 => {
                    b.view_today(window, cx);
                    "today"
                }
                2 => {
                    b.page = Page::CalendarGrid;
                    "calendar"
                }
                3 => {
                    let Some(project) = b
                        .planner
                        .projects()
                        .iter()
                        .find(|p| !p.archived && p.template.is_none())
                    else {
                        return "no-board";
                    };
                    b.page = Page::Project(project.id);
                    "board"
                }
                4 => {
                    b.page = Page::Inbox;
                    b.start_search(window, cx);
                    "open-search"
                }
                5 => {
                    let Some(Panel::Search(_, query)) = &b.editors.panel else {
                        return "no-search";
                    };
                    query.update(cx, |input, cx| input.set_value("Task 9", window, cx));
                    "search"
                }
                6 => {
                    b.editors.panel = None;
                    b.capture
                        .update(cx, |field, cx| field.set_value("a", window, cx));
                    "echo"
                }
                7 => {
                    b.capture
                        .update(cx, |field, cx| field.set_value("", window, cx));
                    window.resize(size(px(560.), px(680.)));
                    "narrow"
                }
                _ => {
                    window.resize(size(px(1180.), px(680.)));
                    "wide"
                }
            };
            cx.notify();
            name
        });
        window.on_next_frame(move |window, cx| {
            eprintln!("trace {name} {}", start.elapsed().as_micros());
            if step < 9 * 31 - 1 {
                switch(board, window, step + 1);
            } else {
                board.update(cx, |b, cx| {
                    b.editors.panel = None;
                    cx.notify();
                });
                window.on_next_frame(move |window, _| {
                    let now = Instant::now();
                    scroll(board, window, now, now);
                });
            }
        });
    });
}

fn scroll(board: Entity<Board>, window: &Window, start: Instant, last: Instant) {
    window.on_next_frame(move |window, cx| {
        let now = Instant::now();
        let elapsed = (now - start).as_secs_f32();
        eprintln!("trace scroll {}", (now - last).as_micros());
        if elapsed >= 15. {
            cx.quit();
            return;
        }
        // Travel 300 rows in each direction over a fixed 15 second path.
        let position = 40. * elapsed.min(15. - elapsed);
        board.update(cx, |b, cx| {
            let rows = b.selection.rows.as_ref().expect("Inbox list");
            rows.state.scroll_to(ListOffset {
                item_ix: (position as usize).min(rows.state.item_count().saturating_sub(1)),
                offset_in_item: px(position.fract() * 45.),
            });
            cx.notify();
        });
        scroll(board, window, start, now);
    });
}
