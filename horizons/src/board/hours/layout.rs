//! The hours the Day page shows, and the columns that overlapping blocks share.
use crate::external::Event;

const MIDNIGHT: u16 = 1440;
// Fit day covers these hours, and stretches to include anything outside them.
const DAY_START: u16 = 7 * 60;
const DAY_END: u16 = 22 * 60;
// Short blocks are drawn, and laid out, as if they lasted this long.
const FIT_SLOT: u16 = 30;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Scale {
    pub(super) start: u16,
    pub(super) end: u16,
    pub(super) fit: bool,
}

impl Scale {
    pub(super) const DETAIL: Self = Self {
        start: 0,
        end: MIDNIGHT,
        fit: false,
    };

    pub(super) fn fitted(spans: impl Iterator<Item = (u16, u16)>) -> Self {
        let (start, end) = spans.fold((DAY_START, DAY_END), |(first, last), (a, b)| {
            (first.min(a / 60 * 60), last.max(b.div_ceil(60) * 60))
        });
        Self {
            start,
            end: end.min(MIDNIGHT),
            fit: true,
        }
    }

    pub(super) fn fraction(self, minute: f32) -> f32 {
        (minute - f32::from(self.start)) / f32::from(self.end - self.start)
    }

    // Keeps a short block at the end of the day inside the fitted grid.
    pub(super) fn drawn_start(self, start: u16) -> u16 {
        if self.fit {
            start.min(self.end - FIT_SLOT)
        } else {
            start
        }
    }

    pub(super) fn layout(self, entries: Vec<(Key<'_>, u16, u16)>) -> Vec<Block<'_>> {
        let minimum = if self.fit { FIT_SLOT } else { 20 };
        layout(entries, minimum, |start| self.drawn_start(start))
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Key<'a> {
    Task(i64),
    Event(&'a Event),
}

#[derive(Debug)]
pub(super) struct Block<'a> {
    pub(super) key: Key<'a>,
    pub(super) start: u16,
    pub(super) end: u16,
    pub(super) column: usize,
    pub(super) width: usize,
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
pub(super) fn overlaps((a, b): (u16, u16), (c, d): (u16, u16)) -> bool {
    a < d && c < b
}

#[core::prelude::v1::test]
fn overlapping_blocks_share_columns() {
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
        day: chrono::NaiveDate::default(),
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
