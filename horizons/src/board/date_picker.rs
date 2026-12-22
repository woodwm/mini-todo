use super::*;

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
    pub(super) fn period_heading(
        &self,
        label: String,
        font_size: f32,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let scale = self.page.calendar_scale();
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
            .child(prev)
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
                    .items_center()
                    .min_w_0()
                    .gap_1()
                    .px_1()
                    .h(px(font_size + 10.))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.wash))
                    .child(
                        div()
                            .font_family("Georgia")
                            .text_size(px(font_size))
                            .line_height(px(font_size + 6.))
                            .min_w_0()
                            .truncate()
                            .child(label),
                    )
                    .child(icon("chevron-down", p.muted).size(px(12.)))
                    .on_click(cx.listener(|b, e: &ClickEvent, _, cx| {
                        b.open(Panel::DatePicker, e.position(), cx)
                    })),
            )
            .child(next)
            .child(
                ui::secondary("period-current", scale.title(), p)
                    .text_xs()
                    .px_1()
                    .on_click(cx.listener(|b, _, w, cx| b.select_period(today_date(), w, cx))),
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
    cx.simulate_keystrokes("escape");
    draw(cx);
    board.update(cx, |b, _| {
        assert_eq!(b.selected, start);
        assert!(b.editors.panel.is_none());
    });
}
