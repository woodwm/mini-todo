use super::*;
use crate::external::Event;
use calendar::Dragged;
use chrono::{TimeZone, Timelike};
const HOUR: f32 = 84.;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub(super) enum AnyTime {
    Collapsed,
    #[default]
    Preview,
    Expanded,
}

fn preview_rows(height: f32) -> usize {
    // Reserve the toolbar, footer, date and calendar controls. Share the
    // remaining space with the timeline, budgeting 34 px per simple task.
    ((((height - 200.) * 0.48 - 44.) / 34.) as usize).clamp(1, 4)
}

pub(super) fn clock(minutes: u16) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}
pub(super) fn range((a, b): (u16, u16)) -> String {
    format!("{}-{}", clock(a), clock(b))
}
pub(super) fn summary(schedule: Schedule) -> String {
    let mut labels = vec![];
    if let Some(block) = schedule.block {
        labels.push(range(block))
    }
    if schedule.repeat != Repeat::Off {
        labels.push(format!("↻ {}", schedule.repeat.label()))
    }
    labels.join("  ")
}

pub(super) fn parse_clock(s: &str) -> Result<u16, ()> {
    let (h, m) = s.trim().split_once(':').ok_or(())?;
    if m.len() != 2 || h.len() > 2 {
        return Err(());
    }
    let h = h.parse::<u16>().map_err(|_| ())?;
    let m = m.parse::<u16>().map_err(|_| ())?;
    if h > 24 || m > 59 || h == 24 && m != 0 {
        return Err(());
    }
    Ok(h * 60 + m)
}
pub(super) fn parse_range(text: &str) -> Result<Option<(u16, u16)>, ()> {
    if text.is_empty() {
        return Ok(None);
    }
    let (a, b) = text.split_once(['-', '–']).ok_or(())?;
    let (a, b) = (parse_clock(a)?, parse_clock(b)?);
    if a >= b {
        return Err(());
    }
    Ok(Some((a, b)))
}

#[derive(Debug, Clone, Copy)]
enum Key<'a> {
    Task(i64),
    Event(&'a Event),
}

#[derive(Debug)]
struct Block<'a> {
    key: Key<'a>,
    start: u16,
    end: u16,
    column: usize,
    width: usize,
}

// Greedy interval partitioning. Each connected group shares the same column widths.
fn layout(mut blocks: Vec<(Key<'_>, u16, u16)>) -> Vec<Block<'_>> {
    blocks.sort_by_key(|&(_, a, b)| (a, b));
    let mut out: Vec<Block> = Vec::new();
    let mut ends = Vec::<u16>::new();
    let mut first = 0;
    for (key, start, end) in blocks {
        if ends.iter().all(|t| *t <= start) {
            for b in &mut out[first..] {
                b.width = ends.len();
            }
            ends.clear();
            first = out.len();
        }
        let col = ends.iter().position(|t| *t <= start).unwrap_or(ends.len());
        if col == ends.len() {
            ends.push(0)
        }
        ends[col] = end.max(start + 20);
        out.push(Block {
            key,
            start,
            end,
            column: col,
            width: 1,
        });
    }
    for b in &mut out[first..] {
        b.width = ends.len()
    }
    out
}

// Layout reserves 20 minutes for readability. Conflict checks use actual half-open intervals.
fn overlaps((a, b): (u16, u16), (c, d): (u16, u16)) -> bool {
    a < d && c < b
}

fn regular_day(day: NaiveDate) -> bool {
    let midnight = |date: NaiveDate| {
        Local
            .from_local_datetime(&date.and_hms_opt(0, 0, 0)?)
            .single()
    };
    matches!(
        (midnight(day), day.succ_opt().and_then(midnight)),
        (Some(a), Some(b)) if b - a == Duration::days(1)
    )
}

fn block_height(start: u16, end: u16) -> f32 {
    HOUR * f32::from((end - start).max(20)) / 60.
}

fn position(block: &Block<'_>) -> Div {
    let size = 1. / block.width as f32;
    let height = block_height(block.start, block.end);
    div()
        .absolute()
        .left(relative(size * block.column as f32))
        .w(relative(size))
        .top(px(HOUR * f32::from(block.start) / 60.))
        .h(px(height))
        .px_1()
}

impl Board {
    pub(super) fn repeat_editor(
        &self,
        task: &editor::Plan,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .text_color(p.muted)
                    .child("Repeat after completion"),
            )
            .child(
                ui::segments(p).children(Repeat::ALL.into_iter().map(|value| {
                    ui::segment(
                        ("repeat", value as usize),
                        value.label(),
                        task.repeat == value,
                        p,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(task) = this.plan_mut() {
                            task.repeat = value;
                            task.collapse();
                        }
                        cx.notify()
                    }))
                })),
            )
    }

    pub(super) fn reveal_hours(&mut self) {
        self.position_timeline();
        // Navigation happens before the first render loads this day's events.
        self.pending_timeline = (self.external.visible
            && !self.external.selected.is_empty()
            && (self.external.day != Some(self.selected) || self.external.loading))
            .then_some((self.selected, self.timeline.offset().y));
    }

    pub(super) fn finish_timeline_reveal(&mut self) {
        let Some((day, initial)) = self.pending_timeline else {
            return;
        };
        if self.page != Page::Day || self.selected != day || !self.external.visible {
            self.pending_timeline = None;
            return;
        }
        // GPUI can clamp a late-evening offset to the bottom during layout.
        // Any other movement belongs to the user, even while loading.
        let current = self.timeline.offset().y;
        if current != initial && current != initial.max(-self.timeline.max_offset().y) {
            self.pending_timeline = None;
            return;
        }
        if self.external.day == Some(day) && !self.external.loading {
            self.pending_timeline = None;
            if self.external.events(day).iter().any(|event| !event.all_day) {
                self.position_timeline();
            }
        }
    }

    fn position_timeline(&self) {
        let place = Placement::new(Horizon::Today, self.selected);
        let first = self
            .items
            .iter()
            .filter(|i| place.matches(i))
            .filter_map(|i| i.schedule.block.map(|b| b.0 as usize / 60))
            .chain(
                self.external
                    .events(self.selected)
                    .iter()
                    .filter(|event| !event.all_day)
                    .map(|event| event.start as usize / 60),
            )
            .min();
        let now = local_time();
        let start = match first {
            Some(hour) => hour.saturating_sub(1) as f32,
            None if self.selected == now.date() => {
                (now.time().num_seconds_from_midnight() as f32 / 3600. - 0.5).max(0.)
            }
            None => 7.,
        };
        self.timeline.set_offset(point(px(0.), px(-start * HOUR)));
    }
    fn set_hour(&mut self, id: i64, start: Option<u16>, cx: &mut Context<Self>) {
        let item = self.item(id);
        if item.schedule.extra_days > 0 {
            if start.is_some() {
                self.error = Some("Remove the end date before adding a time.".into());
                cx.notify();
            }
            return;
        }
        let mut schedule = item.schedule;
        let length = schedule.block.map_or(60, |(a, b)| b - a);
        if start.is_some_and(|s| s + length > 1440) {
            self.error = Some("This block would end after midnight".into());
            cx.notify();
            return;
        }
        schedule.block = start.map(|s| (s, s + length));
        if schedule != item.schedule {
            self.write(
                Change::Edit(
                    id,
                    item.title.clone(),
                    item.placement(self.selected),
                    schedule,
                ),
                cx,
            )
        }
    }

    fn slot(&self, start: u16, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id(("slot", start as usize))
            .role(Role::Button)
            .aria_label(format!("Add task at {}", clock(start)))
            .debug_selector(|| format!("hour-slot-{start}"))
            .email_drop(Destination::Hour(self.selected, Some(start)), p, cx)
            .h(px(HOUR / 2.))
            .cursor_pointer()
            .border_t_1()
            .border_color(if start.is_multiple_of(60) {
                p.line
            } else {
                p.field_hover
            })
            .hover(move |s| s.bg(p.today))
            .drag_over::<Dragged>(move |s, _, _, _| {
                s.bg(p.accent.opacity(0.15)).text_color(p.accent)
            })
            .when(cx.has_active_drag(), |s| {
                s.text_color(p.ink.opacity(0.))
                    .text_xs()
                    .pl_2()
                    .child(clock(start))
            })
            .on_drop(
                cx.listener(move |this, d: &Dragged, _, cx| this.set_hour(d.0, Some(start), cx)),
            )
            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                this.open_task(
                    None,
                    Placement::new(Horizon::Today, this.selected),
                    Some((start, (start + 60).min(1440))),
                    Some(e.position()),
                    w,
                    cx,
                )
            }))
    }
    fn task_block(
        &self,
        id: i64,
        b: Block<'_>,
        conflict: bool,
        column_width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let item = self.item(id);
        // Allow a 25px checkbox row, a second line and a gap between tasks.
        let inline = block_height(b.start, b.end) < 46.;
        let mut label = summary(item.schedule);
        if let Some(deadline) = item.deadline {
            label.push_str(&format!(
                " · Due {}",
                planning::day_label(deadline, today_date())
            ));
        }
        let time = div()
            .text_xs()
            .text_color(
                if !item.done && item.deadline.is_some_and(|day| day <= today_date()) {
                    p.accent
                } else {
                    p.muted
                },
            )
            .truncate()
            .child(label.clone());
        position(&b).pb(px(2.)).child(
            div()
                .id(("block", id as u64))
                .role(Role::Button)
                .aria_label(format!("{} · {}", item.title, label))
                .debug_selector(|| "hour-task".into())
                .size_full()
                .overflow_hidden()
                .occlude()
                .rounded_md()
                .bg(p.wash)
                .tooltip(planning::hint(label))
                .cursor_pointer()
                .hover(move |s| s.bg(p.line))
                .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.line))
                .on_drop(cx.listener(move |this, d: &Dragged, _, cx| {
                    if d.0 != id {
                        this.set_hour(d.0, Some(b.start), cx)
                    }
                }))
                .map(|el| self.task_drag_source(el, item, cx))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        this.open(Panel::Menu(id), e.position, cx)
                    }),
                )
                .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                    this.open(Panel::Inspect(id, None), e.position(), cx)
                }))
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap_1()
                        .child(self.tick(item, p, cx))
                        .when(conflict, |s| {
                            s.child(
                                div()
                                    .id(("busy-overlap", id as u64))
                                    .text_xs()
                                    .text_color(p.accent)
                                    .tooltip(planning::hint("Overlaps busy calendar time"))
                                    .child("⚠"),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .pr_2()
                                .when(!inline, |s| s.flex_col())
                                .when(inline, |s| s.items_center().gap_1())
                                .child(
                                    ui::task_title(item, p)
                                        .min_w_0()
                                        .when(inline, |s| s.flex_1())
                                        .truncate(),
                                )
                                .when(!inline || column_width >= 200., |s| {
                                    s.child(time.when(inline, |t| t.max_w(relative(0.5))))
                                }),
                        ),
                ),
        )
    }

    fn event_card(&self, event: &Event, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let source = self.external.source(&event.source);
        let color = source.map_or(p.muted, |s| rgb(s.color));
        let name = source.map_or("Calendar", |s| s.name.as_str());
        let id = event.id.clone();
        let label = event
            .title
            .as_deref()
            .unwrap_or(if event.busy { "Busy" } else { "Event" });
        div()
            .id(SharedString::from(format!("event-{id}")))
            .debug_selector(|| "external-event".into())
            .block_mouse_except_scroll()
            // Capture before the popover's outside-click listener can discard a draft.
            .when(self.editors.panel.is_some(), |s| {
                s.capture_any_mouse_down(|_, _, cx| cx.stop_propagation())
            })
            .cursor_pointer()
            .rounded_md()
            .bg(color.opacity(0.12))
            .hover(move |s| s.bg(color.opacity(0.22)))
            .overflow_hidden()
            .px_2()
            .text_xs()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .h(px(24.))
                    .child(icon("calendar", p.muted).size(px(13.)))
                    .child(div().flex_1().min_w_0().truncate().child(if event.all_day {
                        format!("{label} · {name}")
                    } else {
                        format!("{label} · {}", event.time)
                    })),
            )
            .when(!event.all_day, |s| {
                s.child(div().truncate().text_color(p.muted).child(name.to_owned()))
            })
            .on_drop::<ExternalPaths>(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |b, _, _, cx| {
                cx.stop_propagation();
                b.inspect_event(id.clone(), cx);
            }))
    }

    fn all_day_strip(&self, events: &[&Event], p: Palette, cx: &mut Context<Self>) -> Div {
        let open = self.external.all_day_open;
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .mb_1()
            .child(
                div()
                    .id("calendar-all-day")
                    .when(self.editors.panel.is_some(), |s| {
                        s.capture_any_mouse_down(|_, _, cx| cx.stop_propagation())
                    })
                    .debug_selector(|| "calendar-all-day".into())
                    .cursor_pointer()
                    .py_1()
                    .text_xs()
                    .text_color(p.muted)
                    .hover(move |s| s.text_color(p.accent))
                    .child(format!(
                        "{} All day ({})",
                        if open { "▾" } else { "▸" },
                        events.len()
                    ))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.external.all_day_open = !open;
                        cx.notify()
                    })),
            )
            .when(open, |s| {
                s.child(
                    div()
                        .id("all-day-list")
                        .max_h(px(82.))
                        .overflow_y_scroll()
                        .children(
                            events
                                .iter()
                                .map(|event| self.event_card(event, p, cx).mb_1()),
                        ),
                )
            })
    }

    pub(super) fn hours_page(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let day = Placement::new(Horizon::Today, self.selected);
        let items = self.items.iter().filter(|i| day.shows(i));
        let (all_day, timed): (Vec<_>, Vec<_>) = self
            .external
            .events(self.selected)
            .iter()
            .partition(|e| e.all_day);
        let blocks = layout(
            items
                .clone()
                .filter_map(|i| i.schedule.block.map(|(a, b)| (Key::Task(i.id), a, b)))
                .chain(timed.iter().map(|e| (Key::Event(e), e.start, e.end)))
                .collect(),
        );
        let empty_timeline = blocks.is_empty();
        let show_conflicts = !timed.is_empty() && regular_day(self.selected);
        let dragging_task = cx.has_active_drag()
            && self
                .task_drag
                .as_ref()
                .and_then(WeakEntity::upgrade)
                .is_some();
        let untimed = items.filter(|i| i.schedule.block.is_none());
        let width = content_width(w, self.sidebar);
        let compact = width < 720.;
        // Page padding, hour labels, and the wide untimed list plus its gap.
        let timeline_width = width - 24. - 55. - if compact { 0. } else { 240. + 12. };
        let now = local_time();
        let count = untimed.clone().count();
        let preview = preview_rows(f32::from(workspace_size(w).height));
        let collapsed = compact && self.any_time == AnyTime::Collapsed;
        let expanded = self.any_time == AnyTime::Expanded;
        let limit = if compact && !expanded { preview } else { count };
        let heading = format!("Any time · {count}");
        let add = |cx: &mut Context<Self>| {
            div()
                .id("add-untimed")
                .role(Role::Button)
                .aria_label("Add an untimed task")
                .debug_selector(|| "add-untimed".into())
                .cursor_pointer()
                .px_2()
                .py_1()
                .rounded_md()
                .text_color(p.muted)
                .hover(move |s| s.bg(p.line))
                .child("+ Add")
                .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                    this.add_at(day, e.position(), w, cx)
                }))
        };
        let header = div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .text_color(p.ink)
            .when(!compact, |s| {
                s.child(div().py_1().px_2().child(heading.clone()))
            })
            .when(compact, |s| {
                s.child(
                    div()
                        .id("toggle-untimed")
                        .debug_selector(|| "toggle-untimed".into())
                        .flex()
                        .items_center()
                        .gap_1()
                        .py_1()
                        .px_1()
                        .cursor_pointer()
                        .rounded_md()
                        .hover(move |s| s.bg(p.line))
                        .child(icon(
                            if collapsed {
                                "chevron-right"
                            } else {
                                "chevron-down"
                            },
                            p.muted,
                        ))
                        .child(heading.clone())
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.any_time = if collapsed {
                                AnyTime::Preview
                            } else {
                                AnyTime::Collapsed
                            };
                            cx.notify();
                        })),
                )
                .child(div().flex_1())
            })
            .when(compact && !collapsed && count > preview, |s| {
                s.child(
                    div()
                        .id("more-untimed")
                        .debug_selector(|| "more-untimed".into())
                        .text_sm()
                        .cursor_pointer()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .hover(move |s| s.bg(p.line))
                        .child(if expanded {
                            "Show less".to_owned()
                        } else {
                            format!("Show {} more", count - preview)
                        })
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.any_time = if expanded {
                                AnyTime::Preview
                            } else {
                                AnyTime::Expanded
                            };
                            cx.notify();
                        })),
                )
            })
            .when(compact, |s| s.child(add(cx)));
        let list = div()
            .id("untimed")
            .email_drop(Destination::Hour(self.selected, None), p, cx)
            .rounded_md()
            .bg(p.field_hover)
            .px_2()
            .py_1()
            .flex()
            .flex_col()
            .min_h_0()
            .flex_shrink_0()
            .when(compact, |s| {
                s.max_h(relative(if expanded { 0.62 } else { 0.48 }))
            })
            .when(!compact, |s| s.w(px(240.)))
            .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.line))
            .on_drop(cx.listener(|this, d: &Dragged, _, cx| this.set_hour(d.0, None, cx)))
            .child(header)
            .when(!collapsed, |s| {
                s.child(
                    div()
                        .id((
                            "untimed-rows",
                            self.selected.num_days_from_ce().cast_unsigned() as usize,
                        ))
                        .min_h_0()
                        .overflow_y_scroll()
                        .when(count == 0, |s| {
                            s.child(
                                div()
                                    .text_xs()
                                    .p_2()
                                    .text_color(p.muted)
                                    .child("Drop a task here to clear its time."),
                            )
                        })
                        .children(untimed.take(limit).map(|i| self.row(i, p, cx)))
                        .when(!compact, |s| s.child(add(cx))),
                )
            });
        let grid = div()
            .id("hours")
            .debug_selector(|| "day-timeline".into())
            .track_scroll(&self.timeline)
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .relative()
            .children((0..24u16).map(|h| {
                div()
                    .flex()
                    .h(px(HOUR))
                    .child(
                        div()
                            .w(px(55.))
                            .text_xs()
                            .text_color(p.muted)
                            .child(clock(h * 60)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(self.slot(h * 60, p, cx))
                            .child(self.slot(h * 60 + 30, p, cx)),
                    )
            }))
            // Paint the time marker behind cards so it cannot strike through titles.
            .when(self.selected == now.date(), |s| {
                s.child(
                    div()
                        .absolute()
                        .left(px(50.))
                        .right_0()
                        .top(px(
                            HOUR * now.time().num_seconds_from_midnight() as f32 / 3600.
                        ))
                        .h(px(1.))
                        .bg(p.accent.opacity(0.65))
                        .child(
                            div()
                                .absolute()
                                .left(px(-3.))
                                .top(px(-3.))
                                .size(px(7.))
                                .rounded_full()
                                .bg(p.accent),
                        ),
                )
            })
            .child(div().absolute().left(px(55.)).right_0().top_0().children(
                blocks.into_iter().map(|b| {
                    match b.key {
                        Key::Task(id) => {
                            let conflict = show_conflicts
                                && timed.iter().any(|e| {
                                    e.busy && overlaps((e.start, e.end), (b.start, b.end))
                                });
                            let column_width = timeline_width / b.width as f32;
                            self.task_block(id, b, conflict, column_width, p, cx)
                        }
                        // Remove only event hitboxes during task drags. The half-hour slots
                        // beneath them then receive the drop without changing any geometry.
                        Key::Event(event) => position(&b)
                            .when(dragging_task, |s| {
                                s.child(div().size_full().rounded_md().bg(p.wash))
                            })
                            .when(!dragging_task, |s| {
                                s.child(self.event_card(event, p, cx).size_full())
                            }),
                    }
                }),
            ));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .px_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(54.))
                    .flex_shrink_0()
                    .child(self.period_heading(
                        planning::day_label(self.selected, today_date()),
                        if compact { 20. } else { 25. },
                        p,
                        w,
                        cx,
                    ))
                    .child(
                        ui::secondary(
                            "manage-calendars",
                            if compact {
                                "Calendars…"
                            } else {
                                "Manage calendars…"
                            },
                            p,
                        )
                        .role(Role::Button)
                        .aria_label("Manage calendars")
                        .debug_selector(|| "calendar-manage".into())
                        .bg(p.wash)
                        .text_xs()
                        .on_click(cx.listener(|b, _, w, cx| b.open_calendar_settings(w, cx))),
                    ),
            )
            .when(empty_timeline, |s| {
                s.child(
                    div()
                        .debug_selector(|| "empty-timeline-hint".into())
                        .flex_shrink_0()
                        .text_xs()
                        .text_color(p.muted)
                        .pb_1()
                        .child("Drag a task onto the timeline to give it a time."),
                )
            })
            .child(
                div()
                    .id("day-calendars")
                    .max_h(relative(0.4))
                    .flex_shrink_0()
                    .overflow_y_scroll()
                    .child(self.daily_summary(p, cx))
                    .child(self.calendar_controls(p, cx))
                    .when(!all_day.is_empty(), |s| {
                        s.child(self.all_day_strip(&all_day, p, cx))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .when(compact, |s| s.flex_col())
                    .child(list)
                    .child(grid),
            )
    }
}

#[core::prelude::v1::test]
fn compact_day_budgets_rows_for_the_timeline() {
    assert_eq!(preview_rows(400.), 1);
    assert_eq!(preview_rows(440.), 2);
    assert_eq!(preview_rows(680.), 4);
    assert_eq!(preview_rows(1080.), 4);
}

#[core::prelude::v1::test]
fn time_and_overlap() {
    assert_eq!(parse_range("23:15–24:00"), Ok(Some((1395, 1440))));
    for bad in ["12:60-13:00", "9:30-8:00", "10:00-10:00", "23:15-24:01"] {
        assert!(parse_range(bad).is_err())
    }
    let blocks = layout(vec![
        (Key::Task(1), 60, 120),
        (Key::Task(2), 90, 150),
        (Key::Task(3), 120, 210),
        (Key::Task(4), 210, 240),
    ]);
    assert_eq!(
        blocks
            .iter()
            .map(|b| (b.column, b.width))
            .collect::<Vec<_>>(),
        [(0, 2), (1, 2), (0, 2), (0, 1)]
    );
}

#[core::prelude::v1::test]
fn short_events_do_not_extend_busy_intervals() {
    assert!(!overlaps((540, 545), (545, 570)));
    assert!(!overlaps((540, 545), (550, 570)));
    assert!(overlaps((540, 545), (544, 550)));
    let event = Event {
        id: "event".into(),
        day: NaiveDate::default(),
        title: None,
        source: "source".into(),
        start: 540,
        end: 545,
        busy: true,
        all_day: false,
        time: "09:00–09:05".into(),
    };
    let blocks = layout(vec![
        (Key::Event(&event), 540, 545),
        (Key::Task(1), 550, 570),
        (Key::Task(2), 570, 630),
    ]);
    assert!(matches!(blocks[0].key, Key::Event(_)));
    assert_eq!(blocks[0].width, 2);
    assert_eq!(blocks[1].width, 2);
    assert_eq!(blocks[2].width, 1);
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn full_width_meeting_inspects_and_accepts_only_explicit_slot_drop() {
    let root = tempfile::tempdir().unwrap();
    let day = "2028-02-29".parse().unwrap();
    let db = Workspace::open(root.path(), false, day).unwrap();
    db.commit(Change::Create {
        title: "Busy".into(),
        place: Placement::new(Horizon::Today, day),
        parent: None,
        schedule: Schedule {
            block: Some((60, 90)),
            ..Default::default()
        },
        project: None,
    })
    .unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), db.load().unwrap(), vec![], true, w, cx);
        b.page = Page::Day;
        b.selected = day;
        let mut data = crate::external::demo(day);
        data.events = vec![Event {
            id: "only-meeting".into(),
            day,
            title: None,
            source: "sample-work".into(),
            start: 120,
            end: 180,
            busy: true,
            all_day: false,
            time: "02:00–03:00".into(),
        }];
        b.external.visible = true;
        b.external.selected = vec!["sample-work".into()];
        let ticket = b.external.begin(day);
        b.external.apply(ticket, Ok(data));
        b
    });
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    cx.simulate_resize(size(px(1380.), px(850.)));
    draw(cx);
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.open_task(
                None,
                Placement::new(Horizon::Today, day),
                None,
                Some(point(px(20.), px(30.))),
                w,
                cx,
            );
            let Some(Panel::Task(t)) = &b.editors.panel else {
                panic!()
            };
            t.title
                .update(cx, |f, cx| f.set_value("Unsaved draft", w, cx));
        })
    });
    draw(cx);
    let meeting = cx.debug_bounds("external-event").unwrap();
    cx.simulate_click(meeting.center(), Modifiers::default());
    draw(cx);
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            let Some(Panel::Task(t)) = &b.editors.panel else {
                panic!("Event click dismissed draft")
            };
            assert_eq!(t.title.read(cx).value().as_ref(), "Unsaved draft");
            assert!(b.external.detail.is_none());
            b.cancel_plan(w, cx);
        })
    });
    draw(cx);
    let event = cx.debug_bounds("external-event").unwrap();
    let slot = cx.debug_bounds("hour-slot-150").unwrap();
    assert!(event.contains(&slot.center()));
    cx.simulate_click(event.center(), Modifiers::default());
    draw(cx);
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert_eq!(b.external.detail.as_deref(), Some("only-meeting"));
        assert!(b.editors.panel.is_none() && !b.commands.can_undo());
    });
    cx.simulate_keystrokes("escape");
    draw(cx);
    let from = cx.debug_bounds("hour-task").unwrap().center();
    let target = cx.debug_bounds("hour-slot-150").unwrap().center();
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        from + point(px(12.), px(0.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    draw(cx);
    cx.simulate_mouse_move(target, MouseButton::Left, Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("external-event").is_none());
    assert_eq!(db.load().unwrap()[0].schedule.block, Some((60, 90)));
    cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::default());
    draw(cx);
    assert_eq!(db.load().unwrap()[0].schedule.block, Some((150, 180)));
    let event = cx.debug_bounds("external-event").unwrap();
    let task = cx.debug_bounds("hour-task").unwrap();
    assert!(event.right() <= task.left() || task.right() <= event.left());
    cx.simulate_keystrokes("cmd-z");
    draw(cx);
    assert_eq!(db.load().unwrap()[0].schedule.block, Some((60, 90)));
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn compact_day_can_expand_collapse_and_add_without_losing_the_timeline() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(root.path(), false, day).unwrap();
    // Four untimed tasks overflow at minimum height and fit at the taller size.
    for index in 0..4 {
        db.commit(Change::Create {
            title: format!("Untimed {index}"),
            place: Placement::new(Horizon::Today, day),
            parent: None,
            project: None,
            schedule: Schedule::default(),
        })
        .unwrap();
    }
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), db.load().unwrap(), vec![], true, w, cx);
        b.page = Page::Day;
        b
    });
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    let click = |cx: &mut VisualTestContext, selector: &'static str| {
        let at = cx.debug_bounds(selector).unwrap().center();
        cx.simulate_click(at, Modifiers::default());
        draw(cx);
    };
    cx.simulate_resize(size(px(480.), px(440.)));
    draw(cx);
    assert!(cx.debug_bounds("calendar-manage").is_some());
    click(cx, "more-untimed");
    cx.update(|_, cx| assert!(board.read(cx).any_time == AnyTime::Expanded));
    let expanded = cx.debug_bounds("day-timeline").unwrap();
    assert!(expanded.size.height >= px(60.));
    click(cx, "toggle-untimed");
    assert!(cx.debug_bounds("more-untimed").is_none());
    assert!(cx.debug_bounds("day-timeline").unwrap().size.height > expanded.size.height);
    click(cx, "toggle-untimed");
    cx.update(|_, cx| assert!(board.read(cx).any_time == AnyTime::Preview));
    cx.simulate_resize(size(px(560.), px(680.)));
    draw(cx);
    assert!(cx.debug_bounds("more-untimed").is_none());
    click(cx, "add-untimed");
    cx.update(|_, cx| assert!(matches!(board.read(cx).editors.panel, Some(Panel::Task(_)))));
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn initial_calendar_events_reveal_once_and_respect_manual_scrolling() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], true, w, cx));
    let day = today_date().succ_opt().unwrap();
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.simulate_resize(size(px(560.), px(680.)));
    board.update_in(cx, |b, w, cx| {
        b.external.visible = true;
        b.external.selected = vec!["sample-home".into()];
        b.open_planner(Page::Day, day, w, cx);
        assert_eq!(b.timeline.offset().y, px(-7. * HOUR));
    });
    draw(cx);
    // The Personal sample has a meeting continuing from midnight.
    let manual = point(px(0.), px(-10. * HOUR));
    board.update(cx, |b, _| {
        assert_eq!(b.timeline.offset().y, px(0.));
        b.timeline.set_offset(manual);
        b.external.invalidate();
    });
    draw(cx);
    board.update_in(cx, |b, w, cx| {
        assert_eq!(
            b.timeline.offset(),
            manual,
            "background refresh moved the timeline"
        );
        let next = day.succ_opt().unwrap();
        b.open_planner(Page::Day, next, w, cx);
        let ticket = b.external.begin(next);
        b.timeline.set_offset(manual);
        b.external.apply(ticket, Ok(crate::external::demo(next)));
    });
    draw(cx);
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert_eq!(
            b.timeline.offset(),
            manual,
            "late events overrode user scrolling"
        );
        assert!(b.pending_timeline.is_none());
    });
}
