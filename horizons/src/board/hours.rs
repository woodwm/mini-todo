use super::popover::anchor::{AnchorSource, Hang};
use super::*;
use crate::external::Event;
use calendar::Dragged;
use chrono::{TimeZone, Timelike};
const HOUR: f32 = 84.;
const MIDNIGHT: u16 = 1440;
// Fit day covers these hours, and stretches to include anything outside them.
const DAY_START: u16 = 7 * 60;
const DAY_END: u16 = 22 * 60;
// The fitted grid scrolls rather than squeezing an hour below this height.
const FIT_HOUR: f32 = 28.;
// Short blocks are drawn, and laid out, as if they lasted this long.
const FIT_SLOT: u16 = 30;
const TIME_RULER_WIDTH: f32 = 55.;
const FIT_LINE_HEIGHT: Pixels = px(16.);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Scale {
    start: u16,
    end: u16,
    fit: bool,
}

impl Scale {
    const DETAIL: Self = Self {
        start: 0,
        end: MIDNIGHT,
        fit: false,
    };

    fn fitted(spans: impl Iterator<Item = (u16, u16)>) -> Self {
        let (start, end) = spans.fold((DAY_START, DAY_END), |(first, last), (a, b)| {
            (first.min(a / 60 * 60), last.max(b.div_ceil(60) * 60))
        });
        Self {
            start,
            end: end.min(MIDNIGHT),
            fit: true,
        }
    }

    fn fraction(self, minute: f32) -> f32 {
        (minute - f32::from(self.start)) / f32::from(self.end - self.start)
    }

    // Keeps a short block at the end of the day inside the fitted grid.
    fn drawn_start(self, start: u16) -> u16 {
        if self.fit {
            start.min(self.end - FIT_SLOT)
        } else {
            start
        }
    }

    fn layout(self, entries: Vec<(Key<'_>, u16, u16)>) -> Vec<Block<'_>> {
        let minimum = if self.fit { FIT_SLOT } else { 20 };
        layout(entries, minimum, |start| self.drawn_start(start))
    }
}

struct TimelineHint(String);

impl Render for TimelineHint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .debug_selector(|| "fit-timeline-hint".into())
            .bg(rgb(0x292c36))
            .text_color(rgb(0xffffff))
            .text_body()
            .max_w(px(320.))
            .rounded_md()
            .px_2()
            .py_1()
            .child(self.0.clone())
    }
}

fn timeline_hint(text: String) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |_, cx| cx.new(|_| TimelineHint(text.clone())).into()
}

struct CardParts {
    tick: Option<Stateful<Div>>,
    conflict: bool,
    title: Div,
    time: Div,
}

fn fit_block(
    focus_key: ElementId,
    // A task's block takes the handle that focus can move on from.
    tracked: Option<FocusHandle>,
    card: Stateful<Div>,
    parts: CardParts,
    label: String,
    p: Palette,
) -> impl IntoElement {
    container_query(move |size, window, cx| {
        let focus = tracked.unwrap_or_else(|| {
            let state =
                window.use_keyed_state(focus_key, cx, |_, cx| cx.focus_handle().tab_stop(true));
            state.read(cx).clone()
        });
        let keyboard_focused = window.last_input_was_keyboard() && focus.is_focused(window);
        let CardParts {
            tick,
            conflict,
            title,
            time,
        } = parts;
        let line = size.height.min(FIT_LINE_HEIGHT);
        // The time takes its own line, or the end of a wide one. It never wraps.
        let stacked = size.height >= FIT_LINE_HEIGHT * 2. && size.width >= px(96.);
        let inline = !stacked && size.width >= px(320.);
        let time = time
            .text_caption()
            .line_height(line)
            .debug_selector(|| "fit-timeline-time".into());
        let (below, beside) = if stacked {
            (Some(time), None)
        } else {
            (None, inline.then_some(time))
        };
        let card = card
            .track_focus(&focus)
            .focus_visible(move |s| s.bg(p.accent.opacity(0.28)))
            .role(Role::Button)
            .aria_label(label.clone())
            .tooltip(timeline_hint(label.clone()))
            .flex()
            .flex_col()
            .when(size.height < FIT_LINE_HEIGHT * 2., |s| s.justify_center())
            .px_1()
            .map(|s| {
                if size.height < FIT_LINE_HEIGHT {
                    s.text_detail()
                } else {
                    s.text_body()
                }
            })
            .line_height(line)
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1()
                    .h(line)
                    .min_w_0()
                    .when_some(tick.filter(|_| size.width >= px(56.)), |s, tick| {
                        s.child(tick.h(line))
                    })
                    .when(conflict, |s| {
                        s.child(div().flex_shrink_0().text_color(p.accent).child("⚠"))
                    })
                    .child(
                        title
                            .flex_1()
                            .min_w_0()
                            .debug_selector(|| "fit-timeline-title".into()),
                    )
                    .when_some(beside, |s, time| {
                        s.child(time.flex_shrink_0().max_w(relative(0.5)))
                    }),
            )
            .when_some(below, |s, time| s.child(time.flex_shrink_0()));

        div()
            .size_full()
            .relative()
            .child(card)
            .when(keyboard_focused, |s| {
                s.child(
                    canvas(
                        move |bounds, window, cx| {
                            let view = timeline_hint(label)(window, cx);
                            window.set_tooltip(AnyTooltip {
                                view,
                                mouse_position: point(bounds.left() + px(4.), bounds.bottom()),
                                check_visible_and_update: std::rc::Rc::new(move |_, window, _| {
                                    focus.is_focused(window) && window.last_input_was_keyboard()
                                }),
                            });
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
            })
    })
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub(super) enum AnyTime {
    #[default]
    Collapsed,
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
fn layout(
    mut blocks: Vec<(Key<'_>, u16, u16)>,
    minimum: u16,
    drawn_start: impl Fn(u16) -> u16,
) -> Vec<Block<'_>> {
    blocks.sort_by_key(|&(_, a, b)| (a, b));
    let mut out: Vec<Block> = Vec::new();
    let mut ends = Vec::<u16>::new();
    let mut first = 0;
    for (key, start, end) in blocks {
        let top = drawn_start(start);
        if ends.iter().all(|t| *t <= top) {
            for b in &mut out[first..] {
                b.width = ends.len();
            }
            ends.clear();
            first = out.len();
        }
        let col = ends.iter().position(|t| *t <= top).unwrap_or(ends.len());
        if col == ends.len() {
            ends.push(0)
        }
        ends[col] = end.max(top + minimum);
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

// Conflict checks use actual half-open intervals, including in the zoomed view.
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

fn position(block: &Block<'_>, scale: Scale) -> Div {
    let size = 1. / block.width as f32;
    let start = f32::from(block.start);
    let height = block_height(block.start, block.end);
    div()
        .absolute()
        .left(relative(size * block.column as f32))
        .w(relative(size))
        .map(|s| {
            if scale.fit {
                let top = scale.fraction(f32::from(scale.drawn_start(block.start)));
                let bottom = scale.fraction(f32::from(block.end));
                s.top(relative(top))
                    .h(relative(bottom - top))
                    .min_h(px(FIT_HOUR / 2.))
                    .pb(px(1.))
            } else {
                s.top(px(HOUR * start / 60.)).h(px(height)).pb(px(2.))
            }
        })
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
                    .text_detail()
                    .text_color(p.muted)
                    .child("Repeat after completion"),
            )
            .child(
                ui::segments(p).children(Repeat::ALL.into_iter().map(|value| {
                    // No Tab stop: the arrows on the Repeat row change the choice.
                    ui::segment(
                        ("repeat", value as usize),
                        value.label(),
                        task.repeat == value,
                        p,
                    )
                    .role(Role::RadioButton)
                    .aria_label(value.label())
                    .aria_toggled(if task.repeat == value {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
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

    fn day_scale(&self) -> Scale {
        if self.timeline_detail {
            return Scale::DETAIL;
        }
        let place = Placement::new(Horizon::Today, self.selected);
        let now = local_time();
        let minute = (now.time().num_seconds_from_midnight() / 60) as u16;
        Scale::fitted(
            self.items
                .iter()
                .filter(|i| place.shows(i))
                .filter_map(|i| i.schedule.block)
                .chain(
                    self.external
                        .events(self.selected)
                        .iter()
                        .filter(|event| !event.all_day)
                        .map(|event| (event.start, event.end)),
                )
                .chain((self.selected == now.date()).then_some((minute, minute))),
        )
    }

    // Today opens an hour before now. Other days open an hour before their first block.
    fn position_timeline(&mut self) {
        let place = Placement::new(Horizon::Today, self.selected);
        let now = local_time();
        let start = if self.selected == now.date() {
            (now.time().num_seconds_from_midnight() as f32 / 3600. - 1.).max(0.)
        } else {
            self.items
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
                .min()
                .map_or(7., |hour| hour.saturating_sub(1) as f32)
        };
        let scale = self.day_scale();
        self.timeline_start = scale.start;
        let hour = if scale.fit { FIT_HOUR } else { HOUR };
        let top = f32::from(scale.start) / 60.;
        self.timeline
            .set_offset(point(px(0.), px(-(start - top).max(0.) * hour)));
    }
    // Keep the same time at the top when Fit day gains or loses early hours,
    // for example when calendar events arrive after the page has opened.
    pub(super) fn hold_timeline_time(&mut self) {
        if self.page != Page::Day || self.pending_timeline.is_some() {
            return;
        }
        let start = self.day_scale().start;
        let before = std::mem::replace(&mut self.timeline_start, start);
        if !self.timeline_detail && before != start {
            let shift = px((f32::from(start) - f32::from(before)) / 60. * FIT_HOUR);
            let y = (self.timeline.offset().y + shift).min(px(0.));
            self.timeline.set_offset(point(px(0.), y));
        }
    }
    fn set_hour(&mut self, id: i64, start: Option<u16>, w: &mut Window, cx: &mut Context<Self>) {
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
            // A mouse drag can start from a focusable bar. Return focus to the board
            // after rescheduling so its Undo command is immediately available.
            self.focus.focus(w, cx);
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
            .anchor_source(&self.editors.anchors, ("slot", start as usize), Hang::Area)
            .role(Role::Button)
            .aria_label(format!("Add task at {}", clock(start)))
            .debug_selector(|| format!("hour-slot-{start}"))
            .email_drop(Destination::Hour(self.selected, Some(start)), p, cx)
            .map(|s| {
                if self.timeline_detail {
                    s.h(px(HOUR / 2.)).flex_shrink_0()
                } else {
                    s.flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .tooltip(planning::hint(clock(start)))
                }
            })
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
                    .text_detail()
                    .pl_2()
                    .child(clock(start))
            })
            .on_drop(
                cx.listener(move |this, d: &Dragged, w, cx| this.set_hour(d.0, Some(start), w, cx)),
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
    ) -> AnyElement {
        let item = self.item(id);
        let fit = !self.timeline_detail;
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
            .text_detail()
            .text_color(
                if !item.done && item.deadline.is_some_and(|day| day <= today_date()) {
                    p.accent
                } else {
                    p.muted
                },
            )
            .truncate()
            .child(label.clone());
        let mut tooltip = format!("{} · {label}", item.title);
        if conflict {
            tooltip.push_str(" · Overlaps busy calendar time");
        }
        let card = div()
            .id(("block", id as u64))
            .role(Role::Button)
            .aria_description(self.description(item))
            .debug_selector(|| "hour-task".into())
            .size_full()
            .overflow_hidden()
            .occlude()
            .rounded_md()
            .bg(p.wash)
            .cursor_pointer()
            .hover(move |s| s.bg(if fit { p.today } else { p.line }))
            .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.line))
            .on_drop(cx.listener(move |this, d: &Dragged, w, cx| {
                if d.0 != id {
                    this.set_hour(d.0, Some(b.start), w, cx)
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
            }));
        if fit {
            let color = if conflict {
                p.accent.opacity(0.2)
            } else {
                p.line
            };
            fit_block(
                ("hour-task-focus", id as u64).into(),
                Some(self.row_handle(id, focus::TASK, cx)),
                card.bg(color),
                CardParts {
                    tick: Some(self.small_tick(item, p, cx)),
                    conflict,
                    title: ui::task_title(item, p).truncate(),
                    time,
                },
                tooltip,
                p,
            )
            .into_any_element()
        } else {
            crate::board::date_picker::quiet_focus(card, p)
                .track_focus(&self.row_handle(id, focus::TASK, cx))
                .aria_label(tooltip.clone())
                .tooltip(planning::hint(tooltip))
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
                                    .text_detail()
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
                )
                .into_any_element()
        }
    }

    fn event_card(&self, event: &Event, fit: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let source = self.external.source(&event.source);
        let color = source.map_or(p.muted, |s| rgb(s.color));
        let name = source.map_or("Calendar", |s| s.name.as_str());
        let id = event.id.clone();
        let fit = fit && !event.all_day;
        let label = event
            .title
            .as_deref()
            .unwrap_or(if event.busy { "Busy" } else { "Event" });
        let card = div()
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
            .hover(move |s| s.bg(color.opacity(if fit { 0.30 } else { 0.22 })))
            .when(!event.all_day, |s| s.size_full())
            .overflow_hidden()
            .px_2()
            .on_drop::<ExternalPaths>(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener({
                let id = id.clone();
                move |b, _, _, cx| {
                    cx.stop_propagation();
                    b.inspect_event(id.clone(), cx);
                }
            }));
        let content = if fit {
            fit_block(
                SharedString::from(format!("hour-event-focus-{id}")).into(),
                None,
                card.bg(color.opacity(0.22)),
                CardParts {
                    tick: None,
                    conflict: false,
                    title: div().truncate().child(label.to_owned()),
                    time: div()
                        .truncate()
                        .text_color(p.muted)
                        .child(event.time.clone()),
                },
                format!("{label} · {} · {name}", event.time),
                p,
            )
            .into_any_element()
        } else {
            let time = if event.all_day {
                "All day"
            } else {
                event.time.as_str()
            };
            crate::board::date_picker::quiet_focus(card, p)
                .role(Role::Button)
                .aria_label(format!("{label} · {time} · {name}"))
                .text_detail()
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
                .into_any_element()
        };
        div().child(content)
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
                    .role(Role::Button)
                    .aria_label(format!("All day events, {}", events.len()))
                    .aria_expanded(open)
                    .map(|s| ui::keyboard_control(s, p))
                    .cursor_pointer()
                    .py_1()
                    .text_detail()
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
                                .map(|event| self.event_card(event, false, p, cx).mb_1()),
                        ),
                )
            })
    }

    fn timeline_grid(
        &self,
        scale: Scale,
        blocks: Vec<Block<'_>>,
        minute: Option<f32>,
        column_width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let fit = scale.fit;
        let dragging_task = cx.has_active_drag()
            && self
                .task_drag
                .as_ref()
                .and_then(WeakEntity::upgrade)
                .is_some();
        let timed = self.external.events(self.selected);
        let show_conflicts =
            timed.iter().any(|e| !e.all_day && e.busy) && regular_day(self.selected);
        let hours = scale.start / 60..scale.end / 60;
        let grid = div()
            .relative()
            .flex_shrink_0()
            .when(fit, |s| {
                s.flex()
                    .flex_col()
                    .flex_grow(1.)
                    // Ignore content height, so drag labels cannot resize the grid.
                    .flex_basis(px(0.))
                    .min_h(px(FIT_HOUR * f32::from(hours.end - hours.start)))
            })
            .children(hours.map(|h| {
                div()
                    .flex()
                    .map(|s| {
                        if fit {
                            s.flex_1().min_h_0()
                        } else {
                            s.h(px(HOUR)).flex_shrink_0()
                        }
                    })
                    .child(
                        div()
                            .w(px(TIME_RULER_WIDTH))
                            .relative()
                            .text_caption()
                            .text_color(p.muted)
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .line_height(px(13.))
                                    .debug_selector(|| format!("hour-label-{h}"))
                                    .child(clock(h * 60)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_h_0()
                            .flex_1()
                            .child(self.slot(h * 60, p, cx))
                            .child(self.slot(h * 60 + 30, p, cx)),
                    )
            }))
            .when(fit, |s| {
                s.child(
                    div()
                        .absolute()
                        .left_0()
                        .bottom_0()
                        .text_caption()
                        .line_height(px(13.))
                        .text_color(p.muted)
                        .child(clock(scale.end)),
                )
            })
            // Paint the time marker behind cards so it cannot strike through titles.
            .when_some(
                minute.filter(|minute| {
                    *minute >= f32::from(scale.start) && *minute < f32::from(scale.end)
                }),
                |s, minute| {
                    s.child(
                        div()
                            .absolute()
                            .left(px(TIME_RULER_WIDTH - 5.))
                            .right_0()
                            .map(|s| {
                                if fit {
                                    s.top(relative(scale.fraction(minute)))
                                } else {
                                    s.top(px(HOUR * minute / 60.))
                                }
                            })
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
                },
            )
            .child(
                div()
                    .absolute()
                    .left(px(TIME_RULER_WIDTH))
                    .right_0()
                    .top_0()
                    .when(fit, |s| s.bottom_0())
                    .children(blocks.into_iter().map(|b| {
                        let frame = position(&b, scale);
                        match b.key {
                            Key::Task(id) => {
                                let conflict = show_conflicts
                                    && timed.iter().any(|e| {
                                        !e.all_day
                                            && e.busy
                                            && overlaps((e.start, e.end), (b.start, b.end))
                                    });
                                let width = column_width / b.width as f32;
                                frame.child(self.task_block(id, b, conflict, width, p, cx))
                            }
                            // Task drops pass through calendar events to the half-hour slot.
                            Key::Event(event) => frame
                                .when(dragging_task, |s| {
                                    s.child(div().size_full().rounded_md().bg(p.wash))
                                })
                                .when(!dragging_task, |s| {
                                    s.child(self.event_card(event, fit, p, cx).size_full())
                                }),
                        }
                    })),
            );
        div()
            .id("hours")
            .debug_selector(|| "day-timeline".into())
            .track_scroll(&self.timeline)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(grid)
    }

    /// How many of the untimed tasks Any time shows.
    fn untimed_shown(&self, count: usize, w: &Window) -> usize {
        let inline = content_width(w, self.sidebar) < 720.;
        match self.any_time {
            AnyTime::Collapsed if inline => 0,
            AnyTime::Expanded => count,
            _ if inline => preview_rows(f32::from(workspace_size(w).height)).min(count),
            _ => count,
        }
    }

    /// Day's tasks in the order drawn: the rows of Any time and the blocks on
    /// the timeline, which a narrow fitted day puts first.
    pub(super) fn day_ids(&self, w: &Window) -> Vec<i64> {
        let day = Placement::new(Horizon::Today, self.selected);
        let items = self.items.iter().filter(|i| day.shows(i));
        let mut timed: Vec<_> = items
            .clone()
            .filter_map(|i| Some((i.schedule.block?, i.id)))
            .collect();
        timed.sort_by_key(|t| t.0);
        let untimed = items.filter(|i| i.schedule.block.is_none());
        let shown = self.untimed_shown(untimed.clone().count(), w);
        let rows = untimed.take(shown).map(|i| i.id);
        let blocks = timed.into_iter().map(|t| t.1);
        if !self.timeline_detail && content_width(w, self.sidebar) < 720. {
            blocks.chain(rows).collect()
        } else {
            rows.chain(blocks).collect()
        }
    }

    pub(super) fn hours_page(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let day = Placement::new(Horizon::Today, self.selected);
        let items = self.items.iter().filter(|i| day.shows(i));
        let (all_day, timed): (Vec<_>, Vec<_>) = self
            .external
            .events(self.selected)
            .iter()
            .partition(|e| e.all_day);
        let entries = items
            .clone()
            .filter_map(|i| i.schedule.block.map(|(a, b)| (Key::Task(i.id), a, b)))
            .chain(timed.iter().map(|e| (Key::Event(e), e.start, e.end)))
            .collect::<Vec<_>>();
        let empty_timeline = entries.is_empty();
        let untimed = items.filter(|i| i.schedule.block.is_none());
        let width = content_width(w, self.sidebar);
        let compact = width < 720.;
        let fit = !self.timeline_detail;
        let short_fit = fit && workspace_size(w).height < px(520.);
        let inline_list = compact;
        let timeline_width =
            width - 24. - TIME_RULER_WIDTH - if inline_list { 0. } else { 240. + 12. };
        let now = local_time();
        let minute = (self.selected == now.date())
            .then_some(now.time().num_seconds_from_midnight() as f32 / 60.);
        let count = untimed.clone().count();
        let preview = preview_rows(f32::from(workspace_size(w).height));
        let collapsed = inline_list && self.any_time == AnyTime::Collapsed;
        let expanded = self.any_time == AnyTime::Expanded;
        let limit = self.untimed_shown(count, w);
        let heading = format!("Any time · {count}");
        let add = |cx: &mut Context<Self>| {
            div()
                .id("add-untimed")
                .role(Role::Button)
                .aria_label("Add an untimed task")
                .map(|s| ui::keyboard_control(s, p))
                .debug_selector(|| "add-untimed".into())
                .cursor_pointer()
                .px_2()
                .py_1()
                .rounded_md()
                .text_color(p.muted)
                .hover(move |s| s.bg(p.line))
                .child("+ Add")
                .track_focus(&self.row_handle(focus::PAGE, focus::ADD, cx))
                .anchor_source(&self.editors.anchors, "add-untimed", Hang::Control)
                .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                    this.add_at(day, e.position(), w, cx)
                }))
        };
        let header = div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .text_color(p.ink)
            .when(!inline_list, |s| {
                s.child(div().py_1().px_2().child(heading.clone()))
            })
            .when(inline_list, |s| {
                s.child(
                    div()
                        .id("toggle-untimed")
                        .role(Role::Button)
                        .aria_label(heading.clone())
                        .aria_expanded(!collapsed)
                        .map(|s| ui::keyboard_control(s, p))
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
            .when(inline_list && !collapsed && count > preview, |s| {
                s.child(
                    div()
                        .id("more-untimed")
                        .role(Role::Button)
                        .aria_label(if expanded {
                            "Show fewer untimed tasks".to_owned()
                        } else {
                            format!("Show {} more untimed tasks", count - preview)
                        })
                        .aria_expanded(expanded)
                        .map(|s| ui::keyboard_control(s, p))
                        .debug_selector(|| "more-untimed".into())
                        .text_body()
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
            .when(inline_list, |s| s.child(add(cx)));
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
            .when(inline_list, |s| {
                let limit = match (short_fit, expanded) {
                    (true, true) => 0.5,
                    (true, false) => 0.38,
                    (false, true) => 0.62,
                    (false, false) => 0.48,
                };
                s.max_h(relative(limit))
            })
            .when(!inline_list, |s| s.w(px(240.)))
            .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.line))
            .on_drop(cx.listener(|this, d: &Dragged, w, cx| this.set_hour(d.0, None, w, cx)))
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
                                    .text_detail()
                                    .p_2()
                                    .text_color(p.muted)
                                    .child("Drop a task here to clear its time."),
                            )
                        })
                        .children(untimed.take(limit).map(|i| self.tracked_row(i, p, cx)))
                        .when(!inline_list, |s| s.child(add(cx))),
                )
            });
        let scale = self.day_scale();
        let grid = self.timeline_grid(scale, scale.layout(entries), minute, timeline_width, p, cx);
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
                    .h(px(if short_fit { 44. } else { 54. }))
                    .flex_shrink_0()
                    .child(self.period_heading(
                        planning::day_label(self.selected, today_date()),
                        if compact { HEADING } else { DISPLAY },
                        p,
                        w,
                        cx,
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_shrink_0()
                            .gap_1()
                            .child(
                                ui::secondary(
                                    "day-scale",
                                    if fit { "Zoom in" } else { "Fit day" },
                                    p,
                                )
                                .debug_selector(|| "day-scale".into())
                                .text_detail()
                                .on_click(cx.listener(
                                    |b, _, _, cx| {
                                        b.timeline_detail = !b.timeline_detail;
                                        b.reveal_hours();
                                        cx.notify();
                                    },
                                )),
                            )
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
                                .text_detail()
                                .on_click(
                                    cx.listener(|b, _, w, cx| b.open_calendar_settings(w, cx)),
                                ),
                            ),
                    ),
            )
            .when(empty_timeline && !short_fit, |s| {
                s.child(
                    div()
                        .debug_selector(|| "empty-timeline-hint".into())
                        .flex_shrink_0()
                        .text_detail()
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
                    .when(inline_list, |s| s.flex_col())
                    .map(|s| {
                        if fit && compact {
                            s.child(grid).child(list)
                        } else {
                            s.child(list).child(grid)
                        }
                    }),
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
    let blocks = layout(
        vec![
            (Key::Task(1), 60, 120),
            (Key::Task(2), 90, 150),
            (Key::Task(3), 120, 210),
            (Key::Task(4), 210, 240),
        ],
        20,
        |start| start,
    );
    assert_eq!(
        blocks
            .iter()
            .map(|b| (b.column, b.width))
            .collect::<Vec<_>>(),
        [(0, 2), (1, 2), (0, 2), (0, 1)]
    );
}

#[core::prelude::v1::test]
fn fit_day_covers_working_hours_and_stretches_for_the_rest() {
    let hours = |spans: &[(u16, u16)]| {
        let scale = Scale::fitted(spans.iter().copied());
        (scale.start, scale.end)
    };
    assert_eq!(hours(&[]), (DAY_START, DAY_END));
    assert_eq!(hours(&[(540, 600)]), (DAY_START, DAY_END));
    assert_eq!(hours(&[(345, 375), (1350, 1395)]), (300, 1440));
    assert_eq!(hours(&[(1440, 1440)]), (DAY_START, MIDNIGHT));
}

#[core::prelude::v1::test]
fn a_short_block_at_the_end_of_the_fitted_day_does_not_cover_the_one_before() {
    let blocks = Scale::fitted(std::iter::empty())
        .layout(vec![(Key::Task(1), 1260, 1305), (Key::Task(2), 1305, 1320)]);
    assert_eq!(
        blocks
            .iter()
            .map(|b| (b.column, b.width))
            .collect::<Vec<_>>(),
        vec![(0, 2), (1, 2)]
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
    let blocks = layout(
        vec![
            (Key::Event(&event), 540, 545),
            (Key::Task(1), 550, 570),
            (Key::Task(2), 570, 630),
        ],
        20,
        |start| start,
    );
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
    assert!(cx.debug_bounds("more-untimed").is_none());
    click(cx, "toggle-untimed");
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

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn day_timeline_shows_working_hours_in_one_column_and_can_zoom() {
    let root = tempfile::tempdir().unwrap();
    // Another day, so the current time does not stretch the range.
    let day = "2028-02-29".parse().unwrap();
    let db = Workspace::open(root.path(), false, day).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut board = Board::new(db, vec![], vec![], true, w, cx);
        board.page = Page::Day;
        board.selected = day;
        board
    });
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    let click = |cx: &mut VisualTestContext, selector: &'static str| {
        let position = cx.debug_bounds(selector).unwrap().center();
        cx.simulate_click(position, Modifiers::default());
        draw(cx);
    };

    cx.simulate_resize(size(px(1180.), px(760.)));
    draw(cx);
    let view = cx.debug_bounds("day-timeline").unwrap();
    let first = cx.debug_bounds("hour-slot-420").unwrap();
    let last = cx.debug_bounds("hour-slot-1290").unwrap();
    assert!(cx.debug_bounds("hour-slot-390").is_none());
    assert!(cx.debug_bounds("hour-slot-1320").is_none());
    assert!((first.top() - view.top()).abs() <= px(1.));
    assert!((last.bottom() - view.bottom()).abs() <= px(1.));
    assert!(first.size.height >= px(FIT_HOUR / 2.));
    // A wide window keeps untimed tasks beside the timeline.
    assert!(cx.debug_bounds("toggle-untimed").is_none());
    assert!(cx.debug_bounds("add-untimed").unwrap().right() < view.left());

    // A short window scrolls instead of squeezing the hours.
    cx.simulate_resize(size(px(480.), px(440.)));
    draw(cx);
    assert!(cx.debug_bounds("toggle-untimed").is_some());
    let slot = cx.debug_bounds("hour-slot-420").unwrap().size.height;
    assert!((slot - px(FIT_HOUR / 2.)).abs() <= px(1.), "{slot:?}");
    assert!(board.read_with(cx, |b, _| b.timeline.max_offset().y > px(0.)));
    let scale = cx.debug_bounds("day-scale").unwrap();
    assert!(scale.right() <= cx.debug_bounds("calendar-manage").unwrap().left());

    cx.simulate_resize(size(px(1180.), px(760.)));
    draw(cx);
    click(cx, "day-scale");
    board.update(cx, |b, _| assert!(b.timeline_detail));
    assert_eq!(
        cx.debug_bounds("hour-slot-0").unwrap().size.height,
        px(HOUR / 2.)
    );
    click(cx, "day-scale");
    click(cx, "hour-slot-1290");
    cx.update(|_, cx| {
        let Some(Panel::Task(task)) = &board.read(cx).editors.panel else {
            panic!("the last half-hour should open the task editor");
        };
        assert_eq!(task.plan.start.read(cx).value().as_ref(), "21:30");
        assert_eq!(task.plan.end.read(cx).value().as_ref(), "22:30");
    });
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn fitted_blocks_keep_the_title_and_checkbox_when_short_or_narrow() {
    let root = tempfile::tempdir().unwrap();
    // Another day, so the current time does not stretch the range.
    let day: NaiveDate = "2028-02-29".parse().unwrap();
    let db = Workspace::open(root.path(), false, day).unwrap();
    db.commit(Change::Create {
        title: "Review the notes".into(),
        place: Placement::new(Horizon::Today, day),
        parent: None,
        schedule: Schedule {
            block: Some((540, 555)),
            ..Default::default()
        },
        project: None,
    })
    .unwrap();
    let items = db.load().unwrap();
    let task = items[0].id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut board = Board::new(db, items, vec![], false, w, cx);
        board.page = Page::Day;
        board.selected = day;
        board
    });
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));

    // A quarter-hour block and three overlapping ones, at the smallest window too.
    for (width, height) in [(1180., 880.), (480., 440.)] {
        cx.simulate_resize(size(px(width), px(height)));
        draw(cx);
        let card = cx.debug_bounds("hour-task").unwrap();
        let title = cx.debug_bounds("fit-timeline-title").unwrap();
        let tick = cx.debug_bounds("hour-tick").unwrap();
        assert!(title.size.width > px(0.), "{title:?}");
        for part in [title, tick] {
            assert!(part.top() >= card.top() && part.bottom() <= card.bottom());
        }
        if let Some(time) = cx.debug_bounds("fit-timeline-time") {
            // One line, below or beside the title.
            assert!(time.size.height <= FIT_LINE_HEIGHT, "{time:?}");
        }
    }

    for _ in 0..32 {
        cx.simulate_keystrokes("tab");
        draw(cx);
        if cx.debug_bounds("fit-timeline-hint").is_some() {
            break;
        }
    }
    assert!(cx.debug_bounds("fit-timeline-hint").is_some());
    cx.simulate_keystrokes("enter");
    cx.update(|w, cx| {
        w.dispatch_event(
            PlatformInput::KeyUp(KeyUpEvent {
                keystroke: Keystroke::parse("enter").unwrap(),
            }),
            cx,
        );
    });
    draw(cx);
    cx.update(|_, cx| {
        assert!(matches!(board.read(cx).editors.panel, Some(Panel::Inspect(id, _)) if id == task));
    });
    cx.simulate_keystrokes("escape");
    draw(cx);

    let tick = cx.debug_bounds("hour-tick").unwrap().center();
    cx.simulate_click(tick, Modifiers::default());
    draw(cx);
    cx.update(|_, cx| {
        let board = board.read(cx);
        assert!(board.item(task).done);
        assert!(board.editors.panel.is_none());
    });
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn late_early_events_do_not_move_the_fitted_view() {
    let root = tempfile::tempdir().unwrap();
    let day: NaiveDate = "2028-02-29".parse().unwrap();
    let db = Workspace::open(root.path(), false, day).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db, vec![], vec![], true, w, cx);
        b.page = Page::Day;
        b.selected = day;
        b
    });
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    cx.simulate_resize(size(px(480.), px(440.)));
    draw(cx);
    // 09:00 at the top of a grid that starts at 07:00.
    board.update(cx, |b, cx| {
        b.timeline.set_offset(point(px(0.), px(-2. * FIT_HOUR)));
        cx.notify();
    });
    draw(cx);
    board.update(cx, |b, cx| {
        let mut data = crate::external::demo(day);
        data.events = vec![Event {
            id: "early".into(),
            day,
            title: None,
            source: "sample-work".into(),
            start: 300,
            end: 360,
            busy: true,
            all_day: false,
            time: "05:00–06:00".into(),
        }];
        b.external.visible = true;
        b.external.selected = vec!["sample-work".into()];
        let ticket = b.external.begin(day);
        b.external.apply(ticket, Ok(data));
        cx.notify();
    });
    draw(cx);
    // Two more hours above, so 09:00 is now four hours down.
    board.read_with(cx, |b, _| {
        assert_eq!(b.timeline_start, 300);
        assert_eq!(b.timeline.offset().y, px(-4. * FIT_HOUR));
    });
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
        b.timeline_detail = true;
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

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn early_blocks_stretch_the_day_and_reschedule_without_splitting() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(root.path(), false, day).unwrap();
    db.commit(Change::Create {
        title: "Early start".into(),
        place: Placement::new(Horizon::Today, day),
        parent: None,
        schedule: Schedule {
            block: Some((330, 390)),
            ..Default::default()
        },
        project: None,
    })
    .unwrap();
    let items = db.load().unwrap();
    let id = items[0].id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), items, vec![], true, w, cx);
        b.page = Page::Day;
        let mut data = crate::external::demo(day);
        data.events = vec![Event {
            id: "late-meeting".into(),
            day,
            title: Some("Late meeting".into()),
            source: "sample-work".into(),
            start: 1350,
            end: 1380,
            busy: false,
            all_day: false,
            time: "22:30–23:00".into(),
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
    let click = |cx: &mut VisualTestContext, selector: &'static str| {
        let at = cx.debug_bounds(selector).unwrap().center();
        cx.simulate_click(at, Modifiers::default());
        draw(cx);
    };
    cx.simulate_resize(size(px(1180.), px(880.)));
    draw(cx);

    // Scroll to the top; today opens near the current time.
    board.update(cx, |b, cx| {
        b.timeline.set_offset(point(px(0.), px(0.)));
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("hour-slot-300").is_some());
    assert!(cx.debug_bounds("hour-slot-1350").is_some());

    board.update(cx, |b, cx| {
        b.inspect_event("late-meeting".into(), cx);
    });
    cx.update(|_, cx| {
        assert_eq!(
            board.read(cx).external.detail.as_deref(),
            Some("late-meeting")
        )
    });
    cx.simulate_keystrokes("escape");
    draw(cx);

    click(cx, "hour-task");
    cx.update(|_, cx| {
        assert!(
            matches!(board.read(cx).editors.panel, Some(Panel::Inspect(open, _)) if open == id)
        );
    });
    cx.simulate_keystrokes("escape");
    draw(cx);

    let from = cx.debug_bounds("hour-task").unwrap().center();
    let target = cx.debug_bounds("hour-slot-990").unwrap().center();
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        from + point(px(12.), px(0.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    draw(cx);
    cx.simulate_mouse_move(target, MouseButton::Left, Modifiers::default());
    draw(cx);
    cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::default());
    draw(cx);
    let tasks = db.load().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].id, id);
    assert_eq!(tasks[0].schedule.block, Some((990, 1050)));

    cx.simulate_keystrokes("cmd-z");
    draw(cx);
    assert_eq!(db.load().unwrap()[0].schedule.block, Some((330, 390)));
}
