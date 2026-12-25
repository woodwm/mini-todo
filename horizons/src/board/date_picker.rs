use super::*;

/// A focus ring for controls whose text has colours of its own, which the
/// filled ring of `ui::keyboard_control` would hide.
pub(in crate::board) fn quiet_focus(control: Stateful<Div>, p: Palette) -> Stateful<Div> {
    control
        .tab_index(0)
        .focus_visible(move |s| s.bg(p.wash).border_1().border_color(p.accent))
}

impl Page {
    pub(super) fn calendar_scale(self) -> Horizon {
        match self {
            Self::Day => Horizon::Today,
            Self::Week => Horizon::Week,
            Self::Month | Self::CalendarGrid => Horizon::Month,
            Self::Year => Horizon::Year,
            _ => unreachable!("only dated calendar pages have period headings"),
        }
    }
}

impl Board {
    /// The header control that moves every dated view.
    pub(super) fn go_to_date_button(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let compact = w.viewport_size().width < px(580.);
        div()
            .relative()
            .flex_shrink_0()
            .child(
                div()
                    .id("go-to-date")
                    .debug_selector(|| "go-to-date".into())
                    .role(Role::Button)
                    .map(|s| ui::keyboard_control(s, p))
                    .aria_label("Go to date")
                    .aria_expanded(matches!(self.editors.panel, Some(Panel::GoToDate)))
                    .when(compact, |s| s.tooltip(planning::hint("Go to date")))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_color(p.muted)
                    .hover(move |s| s.bg(p.wash))
                    .child(icon("calendar", p.muted))
                    .when(!compact, |s| s.child("Go to date"))
                    .on_click(cx.listener(|b, e: &ClickEvent, _, cx| {
                        b.open(Panel::GoToDate, e.position(), cx)
                    })),
            )
            .map(|s| {
                if let Some(panel @ Panel::GoToDate) = &self.editors.panel {
                    s.child(
                        div()
                            .absolute()
                            .left_0()
                            .top(relative(1.))
                            .child(self.popover(panel, p, w, cx)),
                    )
                } else {
                    s
                }
            })
    }

    pub(super) fn period_heading(
        &self,
        label: String,
        font_size: f32,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let scale = self.page.calendar_scale();
        // Reserve space for the longest labels, including cross-year week ranges. This is
        // only a floor: a label that needs more gets it while the header has room.
        let label_width = font_size
            * match scale {
                Horizon::Today => 8.5,
                Horizon::Week => 14.5,
                Horizon::Month => 9.,
                Horizon::Year => 3.,
                _ => unreachable!("only dated calendar pages have period headings"),
            };
        let arrow = |step| {
            let next = calendar::shift(self.selected, scale, step);
            let valid = (1..=9999).contains(&next.year());
            calendar::period_arrow(("period-step", (step + 1) as usize), step, p)
                .w(px(24.))
                .when(!valid, |s| s.opacity(0.3))
                .when(valid, |s| {
                    s.on_click(cx.listener(move |b, _, w, cx| b.select_period(next, w, cx)))
                })
        };
        let prev = arrow(-1);
        let next = arrow(1);
        div()
            .flex()
            .items_center()
            .min_w_0()
            .relative()
            .map(|s| {
                if let Some(panel @ Panel::DatePicker) = &self.editors.panel {
                    s.child(
                        div()
                            .absolute()
                            .left_0()
                            .top(relative(1.))
                            .child(self.popover(panel, p, w, cx)),
                    )
                } else {
                    s
                }
            })
            .child(
                ui::secondary("period-current", scale.title(), p)
                    .debug_selector(|| "period-current".into())
                    .mr_1()
                    .border_1()
                    .border_color(p.field_border)
                    .text_color(p.ink)
                    .on_click(cx.listener(|b, _, w, cx| b.go_to_date(today_date(), w, cx))),
            )
            .child(prev)
            .child(next)
            .child(
                div()
                    .id("period-heading")
                    .debug_selector(|| "period-heading".into())
                    .role(Role::Button)
                    .map(|s| ui::keyboard_control(s, p))
                    .aria_label(format!(
                        "Change {}, {label}",
                        calendar::name(scale).to_lowercase()
                    ))
                    .aria_expanded(matches!(self.editors.panel, Some(Panel::DatePicker)))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .min_w_0()
                    .px_1()
                    .h(px(font_size + 10.))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.wash))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .debug_selector(|| "period-heading-label".into())
                                    .serif()
                                    // Own size: callers pass a size from the type scale.
                                    .text_size(px(font_size))
                                    .line_height(px(font_size + 6.))
                                    .min_w_0()
                                    .truncate()
                                    .child(label),
                            )
                            .child(icon("chevron-down", p.muted).size(px(12.))),
                    )
                    // Holds the reserved width, less the padding, and gives way when narrow.
                    .child(div().w(px(label_width - 8.)).max_w_full())
                    .on_click(cx.listener(|b, e: &ClickEvent, _, cx| {
                        b.open(Panel::DatePicker, e.position(), cx)
                    })),
            )
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn heading_picker_selects_dates_across_months_and_scales() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, projects, true, w, cx));
    cx.simulate_resize(size(px(480.), px(440.)));
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    for (page, target) in [
        (Page::Day, "pick-2027-01-02"),
        (Page::Week, "pick-2027-01-03"),
        (Page::CalendarGrid, "pick-2026-09-01"),
        (Page::Month, "pick-2026-11-01"),
        (Page::Year, "pick-2028-01-01"),
    ] {
        board.update(cx, |b, cx| {
            b.page = page;
            b.selected = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
            cx.notify();
        });
        draw(cx);
        let heading = cx.debug_bounds("period-heading").unwrap();
        let current = cx.debug_bounds("period-current").unwrap();
        assert!(current.right() <= px(480.));
        cx.simulate_click(heading.center(), Modifiers::default());
        draw(cx);
        let panel = cx.debug_bounds("property-panel").unwrap();
        assert!(
            panel.top() > heading.bottom() && panel.bottom() <= px(440.),
            "{panel:?} {heading:?}"
        );
        let date = cx.debug_bounds(target).unwrap();
        assert!(
            date.top() >= heading.bottom() && date.bottom() <= px(440.),
            "{date:?} {heading:?}"
        );
        cx.simulate_click(date.center(), Modifiers::default());
        draw(cx);
        board.update(cx, |b, _| {
            assert!(b.page == page);
            assert_eq!(format!("pick-{}", b.selected), target);
            assert!(b.editors.panel.is_none());
            assert_eq!(b.periods, [b.selected; 5]);
        });
        // A longer label may widen the heading, but must not move it.
        let moved = cx.debug_bounds("period-heading").unwrap();
        assert_eq!(
            (moved.origin, moved.size.height),
            (heading.origin, heading.size.height)
        );
        assert_eq!(cx.debug_bounds("period-current").unwrap(), current);
        cx.simulate_click(current.center(), Modifiers::default());
        draw(cx);
        board.update(cx, |b, _| {
            assert_eq!(b.selected, today_date());
            assert_eq!(b.periods, [today_date(); 5]);
        });
    }
    // Six calendar rows must fit below the trigger, including the Windows title bar.
    let start = NaiveDate::from_ymd_opt(2026, 8, 1).unwrap();
    board.update_in(cx, |b, w, cx| b.open_planner(Page::Week, start, w, cx));
    draw(cx);
    let heading = cx.debug_bounds("period-heading").unwrap();
    cx.simulate_click(heading.center(), Modifiers::default());
    draw(cx);
    let picker = cx.debug_bounds("property-panel").unwrap();
    let last = cx.debug_bounds("pick-2026-09-06").unwrap();
    assert!(
        picker.top() > heading.bottom() && last.bottom() <= picker.bottom(),
        "{heading:?} {picker:?} {last:?}"
    );
    // A shorter month keeps the panel and its controls in the same place.
    let previous_month = cx.debug_bounds("picker-previous").unwrap();
    cx.simulate_click(previous_month.center(), Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("pick-2026-07-01").is_some());
    assert_eq!(cx.debug_bounds("property-panel").unwrap(), picker);
    assert_eq!(cx.debug_bounds("picker-previous").unwrap(), previous_month);
    cx.simulate_keystrokes("escape");
    draw(cx);
    board.update(cx, |b, _| {
        assert_eq!(b.selected, start);
        assert!(b.editors.panel.is_none());
    });
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn headings_show_in_full_when_there_is_room_and_shrink_when_there_is_not() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, projects, true, w, cx));
    // Another year, so that day and week labels spell it out, and a week that crosses years.
    let date = NaiveDate::from_ymd_opt(2031, 1, 1).unwrap();
    let pages = [
        (Page::Day, planning::day_label(date, today_date())),
        (Page::Week, "30 Dec 2030 – 5 Jan 2031".into()),
        (Page::CalendarGrid, date.format("%b %Y").to_string()),
        (Page::Month, date.format("%B %Y").to_string()),
        (Page::Year, "2031".into()),
    ];
    // The label's laid-out and natural widths, and the right edge of the whole button.
    let mut measure = |page, label: &str, width| {
        cx.simulate_resize(size(px(width), px(680.)));
        board.update(cx, |b, cx| {
            b.page = page;
            b.selected = date;
            cx.notify();
        });
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let shown = cx.debug_bounds("period-heading-label").unwrap().size;
        let natural = cx.update(|w, _| {
            let run = w.text_style().to_run(label.len());
            let font_size = shown.height - px(6.);
            let label = label.to_owned().into();
            w.text_system()
                .shape_line(label, font_size, &[run], None)
                .width
        });
        let right = cx.debug_bounds("period-heading").unwrap().right();
        (shown.width, natural, right)
    };
    for (page, label) in &pages {
        for width in [1180., 560.] {
            let (shown, natural, _) = measure(*page, label, width);
            assert!(
                shown >= natural,
                "{label} at {width}: {shown:?} < {natural:?}"
            );
        }
    }
    let (shown, natural, right) = measure(Page::Week, &pages[1].1, 400.);
    assert!(shown < natural && right <= px(400.), "{shown:?} {right:?}");
}
