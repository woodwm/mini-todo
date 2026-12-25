//! Random planning on devices that are rarely in touch.
use super::*;
use crate::domain::{Column, Email, Step};

/// SplitMix64. A failing seed can be run again.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit.max(1) as u64) as usize
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
    fn pick<'a, T>(&mut self, from: &'a [T]) -> Option<&'a T> {
        from.get(self.below(from.len()))
    }
    fn word(&mut self) -> String {
        let words = ["Plan", "Read", "Write", "Call", "Book", "Fix"];
        format!("{} {}", words[self.below(6)], self.below(50))
    }
    fn place(&mut self) -> Placement {
        let lane = Horizon::ALL[self.below(6)];
        Placement::new(lane, day() + chrono::Days::new(self.below(40) as u64))
    }
    fn schedule(&mut self, place: Placement) -> Schedule {
        if place.lane != Horizon::Today {
            return Schedule::default();
        }
        match self.below(4) {
            0 => Schedule {
                extra_days: 1 + self.below(4) as u32,
                ..Default::default()
            },
            1 => Schedule {
                block: Some((540, 600 + self.below(60) as u16)),
                repeat: Repeat::ALL[self.below(5)],
                ..Default::default()
            },
            2 => Schedule {
                repeat: Repeat::ALL[self.below(5)],
                ..Default::default()
            },
            _ => Schedule::default(),
        }
    }
}

/// One thing a person could do in the app, chosen from what is on screen.
fn action(r: &mut Random, d: &Device) -> Option<Edit> {
    let items = d.items();
    let boards = d.boards();
    let item = r.pick(&items);
    Some(match r.below(24) {
        0..=3 => {
            let place = r.place();
            let schedule = r.schedule(place);
            Edit::Create {
                title: r.word(),
                place,
                parent: item.filter(|_| r.chance(40)).map(|i| i.id),
                schedule,
                project: r
                    .pick(&boards)
                    .filter(|_| r.chance(40))
                    .map(|b| (b.id, None)),
            }
        }
        4 | 5 => Edit::Complete(item?.id, r.chance(75)),
        6 | 7 => {
            let place = r.place();
            let schedule = r.schedule(place);
            item?.edit(r.word(), place, schedule)
        }
        8 | 9 => {
            let item = item?;
            Edit::Details(item.id, item.title.clone(), r.word(), r.word())
        }
        10 => Edit::Delete(item?.id),
        11 => {
            let trash = store::recovery::trash(&d.db).unwrap();
            Edit::Restore(r.pick(&trash)?.0, vec![])
        }
        12 | 13 => {
            let parent = r.pick(&items).filter(|_| r.chance(85)).map(|p| p.id);
            Edit::Link(item?.id, parent)
        }
        14 => Edit::Priority(item?.id, r.chance(50)),
        15 => Edit::Deadline(item?.id, r.chance(70).then(|| r.place().date)),
        16 | 17 => {
            let mut order: Vec<_> = items.iter().map(|i| i.id).collect();
            let from = r.below(order.len());
            let id = (!order.is_empty()).then(|| order.remove(from))?;
            order.insert(r.below(order.len() + 1), id);
            Edit::Order(order)
        }
        18 => {
            let board = r.pick(&boards)?;
            let column = r.pick(&board.columns)?.id;
            Edit::Assign(item?.id, r.chance(85).then_some((board.id, Some(column))))
        }
        19 => {
            let name = format!("Board {}", r.below(4));
            if boards.iter().any(|b| b.name == name) {
                return None;
            }
            let id = crate::Workspace::new_id();
            let mut board = project(id, &name, r.below(6));
            let step = |title: &str, parent| Step {
                title: title.into(),
                lane: Horizon::Week,
                parent,
                column: 0,
            };
            let steps = vec![step("Start", None), step("Then", Some(0))];
            if r.chance(30) {
                board.template = Some(steps);
                Edit::Start(board, vec![], day())
            } else {
                Edit::Start(board, steps, day())
            }
        }
        20 => {
            let board = r.pick(&boards)?;
            let mut columns = board.columns.clone();
            let at = r.below(columns.len());
            match r.below(4) {
                0 if columns.len() > 1 => drop(columns.remove(at)),
                1 => columns[at].name = r.word(),
                2 => columns.rotate_left(1),
                _ => columns.push(Column {
                    id: crate::Workspace::new_id(),
                    name: r.word(),
                    color: r.below(5),
                    collapsed: r.chance(30),
                }),
            }
            Edit::Layout(board.id, columns, vec![])
        }
        21 => {
            let board = r.pick(&boards)?;
            match r.below(3) {
                0 => Edit::Organise(board.id, r.chance(50), r.chance(20)),
                1 => Edit::Project(board.id, None),
                _ => {
                    let name = format!("Board {}", r.below(4));
                    if boards.iter().any(|b| b.name == name) {
                        return None;
                    }
                    Edit::Project(board.id, Some(name))
                }
            }
        }
        22 => {
            let lane = [Horizon::Week, Horizon::Month][r.below(2)];
            let place = Placement::new(lane, day()).period_start();
            let old = store::load_period_notes(&d.db).unwrap().remove(&place);
            let text = if r.chance(25) {
                String::new()
            } else {
                r.word()
            };
            Edit::PeriodNote(place, old.unwrap_or_default(), text)
        }
        _ => {
            let email = Email {
                title: r.word(),
                notes: r.word(),
            };
            Edit::Email(email, r.place(), Schedule::default(), None)
        }
    })
}

/// Returns whether the app accepted the action.
fn act(r: &mut Random, d: &mut Device, at: i64) -> bool {
    d.clock(at);
    if r.chance(15) {
        d.try_undo().unwrap_or(false)
    } else {
        // Some choices are invalid, such as linking a task to its own child.
        action(r, d).is_some_and(|change| d.try_edit(change).is_ok())
    }
}

/// Run one part of the seeds, so that the parts can run at the same time.
/// SYNC_SEED repeats one seed. With SYNC_SEEDS it is the first of that many.
fn seeds(part: u64, count: u64) -> impl Iterator<Item = u64> {
    let number = |name| std::env::var(name).ok().and_then(|s| s.parse::<u64>().ok());
    let first = number("SYNC_SEED");
    let count = number("SYNC_SEEDS").unwrap_or(if first.is_some() { 1 } else { count });
    let first = first.unwrap_or(0);
    (first..first + count).filter(move |seed| seed % PARTS == part)
}

/// More threads are slower, because they wait for each other inside SQLite.
/// To try thousands of seeds, run several processes with different SYNC_SEEDs.
const PARTS: u64 = 2;

macro_rules! in_parts {
    ($run:ident: $($name:ident $part:literal),*) => {
        mod $run {
            $(#[test] fn $name() { super::$run($part); })*
        }
    };
}
in_parts!(one_device: part_0 0, part_1 1);
in_parts!(three_devices: part_0 0, part_1 1);

/// Everything done on one device reaches another, and sending alters nothing.
fn one_device(part: u64) {
    let (mut accepted, mut tried) = (0, 0);
    for seed in seeds(part, 8) {
        let mut r = Random(seed);
        let mut a = Device::with(seed % 2 == 0);
        let b = Device::new();
        for step in 0..60 {
            tried += 1;
            accepted += usize::from(act(&mut r, &mut a, START + step));
            if r.chance(10) {
                let before = a.planner();
                sync(&a, &b);
                assert_eq!(a.planner(), before, "seed {seed}, step {step}");
            }
        }
        let before = a.planner();
        sync(&a, &b);
        assert_eq!(a.planner(), before, "seed {seed}");
    }
    assert!(
        accepted * 2 >= tried,
        "only {accepted} of {tried} were accepted"
    );
}

/// Devices edited apart agree after syncing, whatever was done and in whatever
/// order they met.
fn three_devices(part: u64) {
    let (mut accepted, mut tried) = (0, 0);
    for seed in seeds(part, 10) {
        let mut r = Random(seed ^ 0xbea2);
        let mut devices = [Device::with(seed % 2 == 0), Device::new(), Device::new()];
        // One clock is an hour slow and another a day fast.
        let skew = [0, -3_600_000, 86_400_000];
        for step in 0..150 {
            let which = r.below(3);
            let at = START + step * 60_000 + skew[which];
            tried += 1;
            accepted += usize::from(act(&mut r, &mut devices[which], at));
            if r.chance(6) {
                // One direction only: the reply can get lost.
                let (from, to) = (r.below(3), r.below(3));
                if from != to {
                    send(&devices[from], &devices[to]);
                }
            }
        }
        // Any order of exchanges that connects all three must do.
        let [a, b, c] = &devices;
        let routes = [[(a, b), (b, c), (a, b)], [(b, c), (a, c), (b, c)]];
        for (from, to) in routes[r.below(2)] {
            send(from, to);
            send(to, from);
        }
        assert_eq!(a.planner(), b.planner(), "seed {seed}");
        assert_eq!(b.planner(), c.planner(), "seed {seed}");
        assert_eq!(a.items(), c.items(), "seed {seed}");
        // Nothing left to say: repairs must not travel as new edits.
        for (from, to) in [(a, b), (b, c), (c, a), (a, b)] {
            send(from, to);
        }
        for (from, to) in [(a, b), (b, a), (b, c), (c, b)] {
            assert_eq!(send(from, to), Received::default(), "seed {seed}");
        }
    }
    assert!(
        accepted * 2 >= tried,
        "only {accepted} of {tried} were accepted"
    );
}
