use super::*;

fn demo(day: NaiveDate) -> (tempfile::TempDir, Workspace) {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, day).unwrap();
    seed_board_demo(&db, day).unwrap();
    (root, db)
}

#[::core::prelude::v1::test]
fn list_groups_keep_empty_columns_in_board_order() {
    let day = "2028-02-29".parse().unwrap();
    let (_root, db) = demo(day);
    let (mut items, projects) = db.read_snapshot(true).unwrap();
    let mut board = projects[0].clone();
    board.columns.reverse();
    board.columns[0].collapsed = true;
    let names = |groups: &[(String, Vec<&Item>)]| {
        groups
            .iter()
            .map(|(name, rows)| (name.clone(), rows.len()))
            .collect::<Vec<_>>()
    };
    let expected = [
        ("Published", 0),
        ("Review", 0),
        ("Writing", 1),
        ("Experiments", 3),
        ("Ideas", 2),
    ]
    .map(|(name, count)| (name.to_owned(), count));
    assert_eq!(names(&list_groups(&board, items.iter(), false)), expected);
    assert!(
        list_groups(&board, std::iter::empty(), false)
            .iter()
            .map(|(name, _)| name)
            .eq(board.columns.iter().map(|column| &column.name))
    );

    // Cards whose column is gone follow the board's columns.
    items[0].column = None;
    items[1].column = Some(-1);
    let groups = list_groups(&board, items.iter(), false);
    assert_eq!(groups.len(), board.columns.len() + 1);
    let (label, rows) = groups.last().unwrap();
    assert_eq!((label.as_str(), rows.len()), ("No column", 2));

    // Periods are not the board's own stages, so empty ones stay out.
    assert!(list_groups(&board, std::iter::empty(), true).is_empty());
    assert!(
        list_groups(&board, items.iter(), true)
            .iter()
            .all(|(_, rows)| !rows.is_empty())
    );
}

#[cfg(all(debug_assertions, target_os = "macos", feature = "preview"))]
mod drawn {
    use super::*;

    fn open<'a>(
        app: &'a mut TestAppContext,
        db: &Workspace,
    ) -> (Entity<Board>, &'a mut VisualTestContext) {
        let (items, projects) = db.read_snapshot(true).unwrap();
        let project = projects[0].id;
        app.update(gpui_kit::init);
        app.add_window_view(|w, cx| {
            let mut b = Board::new(db.clone(), items, projects, false, w, cx);
            b.page = Page::Project(project);
            b.lists.insert(project);
            b
        })
    }

    fn resize(cx: &mut VisualTestContext, width: f32) {
        cx.simulate_resize(size(px(width), px(900.)));
        // The second frame follows any change of layout.
        for _ in 0..2 {
            cx.run_until_parked();
            cx.update(|w, cx| w.draw(cx).clear(cx));
        }
    }

    fn find(cx: &mut VisualTestContext, name: &str, id: i64) -> Option<Bounds<Pixels>> {
        cx.debug_bounds(format!("{name}-{id}").leak())
    }

    fn bounds(cx: &mut VisualTestContext, name: &str, id: i64) -> Bounds<Pixels> {
        find(cx, name, id).unwrap_or_else(|| panic!("{name}-{id} is not drawn"))
    }

    /// An open row is named for its drop target instead.
    fn row(cx: &mut VisualTestContext, id: i64) -> Bounds<Pixels> {
        find(cx, "reorder-row", id).unwrap_or_else(|| bounds(cx, "task-row", id))
    }

    #[::core::prelude::v1::test]
    fn list_draws_every_column_including_empty_ones() {
        let (_root, db) = demo(today_date());
        let columns = db.read_snapshot(true).unwrap().1[0].columns.clone();
        let mut app = TestAppContext::single();
        let (_, cx) = open(&mut app, &db);
        for width in [1180., 560.] {
            resize(cx, width);
            let headings: Vec<_> = columns
                .iter()
                .map(|column| bounds(cx, "list-column", column.id))
                .collect();
            assert!(headings.windows(2).all(|h| h[0].bottom() <= h[1].top()));
            // The last two are empty, and take no more than their heading.
            assert!(headings[4].top() - headings[3].bottom() < px(30.));
        }
    }

    #[::core::prelude::v1::test]
    fn list_details_line_up_and_long_titles_stay_clear_of_them() {
        let today = today_date();
        let (_root, db) = demo(today);
        let items = db.read_snapshot(true).unwrap().0;
        let titles = [
            "Submit the revised manuscript with every supplementary table and figure ".repeat(3),
            "提交修订后的论文以及所有补充材料和图表".repeat(8),
            "Unbroken".repeat(30),
        ];
        // The first card has subtasks. Give it and two more every other detail.
        let ids: Vec<i64> = items
            .iter()
            .filter(|i| i.project.is_some())
            .take(3)
            .map(|i| i.id)
            .collect();
        let later = today + Duration::days(400);
        for (&id, title) in ids.iter().zip(&titles) {
            let mut schedule = Schedule::default();
            schedule.block = Some((540, 600));
            db.commit(Change::Edit(
                id,
                title.clone(),
                Placement::new(Horizon::Today, later),
                schedule,
            ))
            .unwrap();
            db.commit(Change::Deadline(id, Some(later))).unwrap();
            db.commit(Change::Priority(id, true)).unwrap();
        }
        let all: Vec<i64> = db
            .load()
            .unwrap()
            .iter()
            .filter(|i| i.project.is_some())
            .map(|i| i.id)
            .collect();
        let mut app = TestAppContext::single();
        let (_, cx) = open(&mut app, &db);

        for width in [1600., 1180., rows::ALIGNED_WIDTH] {
            resize(cx, width);
            let mut columns = None;
            for &id in &all {
                let line = row(cx, id);
                let cells = ["list-title", "list-plan", "list-deadline", "list-subtasks"]
                    .map(|name| bounds(cx, name, id));
                assert!(cells.windows(2).all(|c| c[0].right() <= c[1].left()));
                assert!(line.left() >= px(0.) && cells[3].right() <= line.right());
                assert!(line.right() <= px(width));
                // One line: every cell starts beside the title's first line.
                for cell in &cells[1..] {
                    assert!((cell.top() - cells[0].top()).abs() < px(4.));
                }
                let lefts = [1, 2, 3].map(|n| cells[n].left());
                assert_eq!(*columns.get_or_insert(lefts), lefts);
            }
            let short = bounds(cx, "list-title", all[3]).size.height;
            for &id in &ids {
                assert!(bounds(cx, "list-title", id).size.height > short);
            }
        }

        // Below the breakpoint the details stack under the title again.
        for width in [rows::ALIGNED_WIDTH - 1., 560., 480.] {
            resize(cx, width);
            let mut lines: Vec<_> = all
                .iter()
                .map(|&id| {
                    assert!(find(cx, "list-plan", id).is_none());
                    row(cx, id)
                })
                .collect();
            lines.sort_by(|a, b| a.top().partial_cmp(&b.top()).unwrap());
            assert!(lines.windows(2).all(|l| l[0].bottom() <= l[1].top()));
            assert!(
                lines
                    .iter()
                    .all(|line| line.left() >= px(0.) && line.right() <= px(width))
            );
            assert!(row(cx, ids[0]).size.height > px(80.));
        }
    }

    #[::core::prelude::v1::test]
    fn a_wide_list_row_still_drags_to_reorder_and_opens_from_its_details() {
        let (_root, db) = demo(today_date());
        let columns = db.read_snapshot(true).unwrap().1[0].columns.clone();
        let cards = || {
            db.load()
                .unwrap()
                .iter()
                .filter(|i| i.column == Some(columns[1].id))
                .map(|i| i.id)
                .collect::<Vec<_>>()
        };
        let before = cards();
        let mut app = TestAppContext::single();
        let (board, cx) = open(&mut app, &db);
        resize(cx, 1180.);

        // A details cell is part of the row, so clicking it opens the card.
        let plan = bounds(cx, "list-plan", before[1]).center();
        cx.simulate_click(plan, Modifiers::default());
        resize(cx, 1180.);
        board.update(cx, |b, cx| {
            assert!(
                matches!(b.editors.inspector.as_ref().or(b.editors.panel.as_ref()),
                    Some(Panel::Inspect(id, _)) if *id == before[1])
            );
            b.editors = Default::default();
            cx.notify();
        });
        resize(cx, 1180.);

        let from = row(cx, before[0]);
        let onto = row(cx, before[2]).center();
        let grab = bounds(cx, "list-title", before[0]).center();
        cx.simulate_mouse_down(grab, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(onto, MouseButton::Left, Modifiers::default());
        resize(cx, 1180.);
        let preview = cx.debug_bounds("task-row-drag-preview").unwrap();
        assert!((preview.size.height - from.size.height).abs() < px(4.));
        cx.simulate_mouse_up(onto, MouseButton::Left, Modifiers::default());
        resize(cx, 1180.);
        assert_eq!(cards(), [before[1], before[2], before[0]]);
    }
}
