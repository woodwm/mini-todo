use super::*;

pub(super) const SIDEBAR_WIDTH: f32 = 180.;
const LANE_WIDTH: f32 = 200.;
// Opening the sidebar must not turn a five-lane board back into four lanes.
pub(super) const SIDEBAR_MIN: f32 = SIDEBAR_WIDTH + LANE_WIDTH * Horizon::BOARD.len() as f32;

pub(super) fn sidebar_visible(w: &Window, sidebar: bool) -> bool {
    sidebar && view_size(w).width >= px(SIDEBAR_MIN)
}

pub(super) fn content_width(w: &Window, sidebar: bool) -> f32 {
    f32::from(view_size(w).width)
        - if sidebar_visible(w, sidebar) {
            SIDEBAR_WIDTH
        } else {
            0.
        }
}

pub(super) fn visible_lanes(width: f32) -> usize {
    ((width / LANE_WIDTH).floor() as usize).clamp(1, Horizon::BOARD.len())
}

/// The height of the picture above the lanes, which shows when they all fit.
pub(super) fn banner_height(w: &Window) -> Pixels {
    if workspace_size(w).height < px(566.) {
        px(64.)
    } else {
        px(100.)
    }
}

/// Which columns of Horizons are in view when they do not all fit.
pub(super) struct State {
    pub(super) scroll: ScrollHandle,
    anchor: Horizon,
}

impl Default for State {
    fn default() -> Self {
        Self {
            scroll: ScrollHandle::new(),
            anchor: Horizon::Today,
        }
    }
}

impl Board {
    pub(super) fn reveal_lane(&mut self, lane: Horizon) {
        self.lanes.anchor = lane;
        self.scroll_to_anchor(f32::from(self.lanes.scroll.bounds().size.width));
    }

    fn scroll_to_anchor(&self, width: f32) {
        let count = visible_lanes(width);
        let first = (self.lanes.anchor as usize).min(Horizon::BOARD.len() - count);
        self.lanes
            .scroll
            .set_offset(point(px(-width * first as f32 / count as f32), px(0.)));
    }

    pub(super) fn align_lanes(&mut self, width: f32) {
        let previous = f32::from(self.lanes.scroll.bounds().size.width);
        if (previous - width).abs() < 0.5 {
            return;
        }
        // A manual scroll can supersede a shortcut. Keep the new leading lane
        // across resizes, including a trip through the full five-column layout.
        if previous > 0. {
            let count = visible_lanes(previous);
            let first = (-f32::from(self.lanes.scroll.offset().x) * count as f32 / previous).round()
                as usize;
            let last_start = Horizon::BOARD.len() - count;
            if first != (self.lanes.anchor as usize).min(last_start) {
                self.lanes.anchor = Horizon::BOARD[first.min(last_start)];
            }
        }
        if let Some((Page::Horizons, place)) = self.drafts.inline {
            self.lanes.anchor = place.lane;
        }
        self.scroll_to_anchor(width);
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn compact_board_shows_whole_columns() {
    for (width, expected) in [
        (480., 2),
        (560., 2),
        (600., 3),
        (940., 4),
        (1000., 5),
        (1600., 5),
    ] {
        assert_eq!(visible_lanes(width), expected);
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn compact_shortcuts_scroll_without_changing_periods() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let items = db.load().unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, vec![], true, w, cx));
    cx.simulate_resize(size(px(560.), px(680.)));
    cx.run_until_parked();
    let periods = cx.update(|w, cx| {
        w.draw(cx).clear(cx);
        board.read(cx).periods
    });
    for (button, first) in [
        ("jump-Lifetime", 3),
        ("jump-Week", 1),
        ("jump-Year", 3),
        ("jump-Month", 2),
        ("jump-Day", 0),
    ] {
        let at = cx.debug_bounds(button).expect("compact shortcut").center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.draw(cx).clear(cx);
            let b = board.read(cx);
            assert_eq!(
                b.lanes.scroll.offset().x,
                px(-280. * first as f32),
                "{button}"
            );
            assert_eq!(b.periods, periods);
            assert!(b.editors.panel().is_none() && b.page == Page::Horizons);
        });
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn resize_keeps_the_selected_lane_across_sidebar_transitions() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    cx.simulate_resize(size(px(560.), px(680.)));
    cx.update(|w, cx| w.draw(cx).clear(cx));
    let at = cx.debug_bounds("jump-Lifetime").unwrap().center();
    cx.simulate_click(at, Modifiers::default());
    cx.update(|w, cx| w.draw(cx).clear(cx));
    for (width, lanes, sidebar) in [
        (720., 3, false),
        (900., 4, false),
        (1000., 5, false),
        (1120., 5, false),
        (1180., 5, true),
        (1440., 5, true),
        (480., 2, false),
    ] {
        cx.simulate_resize(size(px(width), px(680.)));
        cx.update(|w, cx| {
            w.draw(cx).clear(cx);
            let b = board.read(cx);
            let actual = content_width(w, b.sidebar);
            assert_eq!(sidebar_visible(w, b.sidebar), sidebar);
            assert_eq!(visible_lanes(actual), lanes);
            assert_eq!(b.lanes.scroll.bounds().size.width, px(actual));
            let expected = -actual * (Horizon::BOARD.len() - lanes) as f32 / lanes as f32;
            assert!(
                (b.lanes.scroll.offset().x - px(expected)).abs() <= px(1.),
                "width {width}"
            );
        });
    }
}
