use super::*;
use crate::external::Event;

// Events are sorted by local start time within a day. Count overlapping busy
// intervals once, including when multiple accounts list the same meeting.
fn busy_minutes(events: &[Event]) -> u16 {
    let mut end = 0;
    let mut minutes = 0;
    for event in events.iter().filter(|e| e.busy) {
        if event.all_day {
            return 1440;
        }
        minutes += event.end.saturating_sub(end.max(event.start));
        end = end.max(event.end);
    }
    minutes
}

fn duration_label(minutes: u16) -> String {
    match (minutes / 60, minutes % 60) {
        (0, 0) => "No busy time".into(),
        (0, m) => format!("{m}m busy"),
        (h, 0) => format!("{h}h busy"),
        (h, m) => format!("{h}h {m}m busy"),
    }
}

impl Board {
    pub(in crate::board) fn availability_status(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let calendar = &self.external;
        let label = if calendar.loading {
            "Loading calendars…"
        } else if calendar.error.is_some() {
            "Calendar error"
        } else if calendar.visible && calendar.missing_count() > 0 {
            "Calendars missing"
        } else {
            return None;
        };
        Some(
            ui::secondary("availability-status", label, p)
                .aria_label(format!("{label}. Open calendar settings"))
                .text_detail()
                .when(!calendar.loading, |s| s.text_color(p.accent))
                .on_click(cx.listener(|b, _, w, cx| b.open_calendar_settings(w, cx))),
        )
    }

    // Day cells show event counts. A month planner column summarizes a week
    // by occupied dates so a multi-day event isn't counted as separate meetings.
    pub(in crate::board) fn availability(
        &self,
        date: NaiveDate,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let weekly = self.page == Page::Month;
        let grid = self.page == Page::CalendarGrid;
        let mut count = 0;
        let mut busy = 0;
        for offset in 0..if weekly { 7 } else { 1 } {
            let events = self.external.events(date + Duration::days(offset));
            count += if weekly {
                usize::from(!events.is_empty())
            } else {
                events.len()
            };
            busy += busy_minutes(events);
        }
        if count == 0 {
            return None;
        }
        let unit = if weekly { "day" } else { "event" };
        let summary = format!(
            "{count} {unit}{} · {}",
            if count == 1 { "" } else { "s" },
            duration_label(busy)
        );
        let label = if grid {
            if count > 99 {
                "99+".into()
            } else {
                count.to_string()
            }
        } else if weekly {
            summary.clone()
        } else {
            format!("{count} · {}", duration_label(busy))
        };
        let (page, target) = if weekly {
            (
                Page::Week,
                super::super::weeks::week_anchor(self.selected, date),
            )
        } else {
            (Page::Day, date)
        };
        let key = date.num_days_from_ce().cast_unsigned() as usize;
        Some(
            ui::keyboard_control(div().id(("calendar-availability", key)), p)
                .debug_selector(|| format!("calendar-availability-{date}"))
                .role(Role::Button)
                .aria_label(format!("Open calendar for {date}, {summary}"))
                .flex()
                .items_center()
                .gap_1()
                .min_w_0()
                .flex_shrink_0()
                .rounded_md()
                .cursor_pointer()
                .text_detail()
                .text_color(p.muted)
                .hover(move |s| s.bg(p.line).text_color(p.ink))
                .when(grid, |s| s.h(px(20.)))
                .when(!grid, |s| s.mt_1().px_1().h(px(24.)).bg(p.wash))
                .child(icon("calendar", p.muted).size(px(12.)).flex_shrink_0())
                .child(div().min_w_0().truncate().child(label))
                .on_click(cx.listener(move |b, _, w, cx| {
                    cx.stop_propagation();
                    b.open_planner(page, target, w, cx)
                })),
        )
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn availability_counts_overlaps_once_and_excludes_free_time() {
    let mut events = crate::external::demo("2028-02-29".parse().unwrap()).events;
    events.retain(|event| event.source == "sample-work");
    assert_eq!(busy_minutes(&events), 90);
    assert_eq!(duration_label(90), "1h 30m busy");
    events[0].busy = true;
    assert_eq!(busy_minutes(&events), 1440);
    assert_eq!(busy_minutes(&[]), 0);
}
