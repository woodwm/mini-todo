use super::{Page, Project};
use horizons_core::Workspace;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Profile {
    Personal,
    Demo,
    BoardDemo,
}

impl Profile {
    pub(crate) fn directory(self, base: &Path) -> PathBuf {
        match self {
            Self::BoardDemo => base.join("Horizons").join("BoardDemo"),
            Self::Demo | Self::Personal => Workspace::profile(base, self == Self::Demo),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Launch {
    pub(crate) profile: Profile,
    page: Option<Page>,
    pub(crate) narrow: bool,
    #[cfg(all(target_os = "macos", feature = "preview"))]
    pub(crate) render: bool,
    pub(super) review: bool,
    pub(super) find: bool,
}

impl Launch {
    pub(crate) fn parse(args: impl IntoIterator<Item = String>) -> Self {
        let flags: HashSet<_> = args.into_iter().collect();
        let profile = if flags.contains("--board-demo") {
            Profile::BoardDemo
        } else if flags.contains("--demo") {
            Profile::Demo
        } else {
            Profile::Personal
        };
        // Historical precedence is independent of command-line order.
        let page = [
            ("--settings", Page::Settings),
            ("--trash", Page::Trash),
            ("--today", Page::Today),
            ("--upcoming", Page::Agenda),
            ("--hours", Page::Day),
            ("--inbox", Page::Inbox),
            ("--months", Page::Year),
            ("--weeks", Page::Month),
            ("--days", Page::Week),
            ("--calendar", Page::CalendarGrid),
        ]
        .into_iter()
        .find_map(|(flag, page)| flags.contains(flag).then_some(page));
        let demo_preview = cfg!(feature = "preview") && profile != Profile::Personal;
        Self {
            profile,
            page,
            narrow: cfg!(feature = "preview") && flags.contains("--narrow"),
            #[cfg(all(target_os = "macos", feature = "preview"))]
            render: demo_preview && flags.contains("--preview"),
            review: demo_preview && flags.contains("--review"),
            find: demo_preview && flags.contains("--find"),
        }
    }

    pub(super) fn initial_page(self, projects: &[Project], startup: Option<&str>) -> Page {
        if self.review {
            return Page::Today;
        }
        if self.profile == Profile::BoardDemo
            && let Some(board) = projects
                .iter()
                .find(|b| !b.archived && b.template.is_none())
        {
            return Page::Project(board.id);
        }
        self.page.unwrap_or(match startup {
            Some("Today") => Page::Today,
            Some("Inbox") => Page::Inbox,
            _ => Page::Horizons,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Launch {
        Launch::parse(args.iter().map(|arg| arg.to_string()))
    }

    #[test]
    fn default_launch_uses_saved_startup_and_isolates_profiles() {
        let base = Path::new("fixture");
        let launch = parse(&[]);
        assert_eq!(launch.profile, Profile::Personal);
        assert_eq!(
            launch.profile.directory(base),
            base.join("Horizons/Personal")
        );
        for (startup, page) in [
            (None, Page::Horizons),
            (Some("unknown"), Page::Horizons),
            (Some("Today"), Page::Today),
            (Some("Inbox"), Page::Inbox),
        ] {
            assert!(launch.initial_page(&[], startup) == page);
        }
        let demo = parse(&["--demo"]);
        assert_eq!(demo.profile, Profile::Demo);
        assert_eq!(demo.profile.directory(base), base.join("Horizons/Demo"));
        for args in [
            ["--demo", "--board-demo"],
            ["--board-demo", "--demo"],
            ["--board-demo", "--settings"],
        ] {
            let launch = parse(&args);
            assert_eq!(launch.profile, Profile::BoardDemo);
            assert_eq!(
                launch.profile.directory(base),
                base.join("Horizons/BoardDemo")
            );
        }
    }

    #[test]
    fn navigation_flags_override_preferences_in_fixed_priority_order() {
        let mut flags = Vec::new();
        for (flag, label) in [
            ("--calendar", "Calendar"),
            ("--days", "Week"),
            ("--weeks", "Month"),
            ("--months", "Year"),
            ("--inbox", "Inbox"),
            ("--hours", "Day"),
            ("--upcoming", "Agenda"),
            ("--today", "Today focus"),
            ("--trash", "Trash"),
            ("--settings", "Settings"),
        ] {
            flags.push(flag);
            for _ in 0..2 {
                assert_eq!(
                    parse(&flags).initial_page(&[], Some("Today")).title(),
                    label
                );
                flags.reverse();
            }
        }
    }

    #[cfg(all(target_os = "macos", feature = "preview"))]
    #[test]
    fn board_applies_saved_preference_then_explicit_demo_overrides() {
        use super::super::{Board, Panel, today_date};
        use gpui_kit::TestAppContext;
        let dir = tempfile::tempdir().unwrap();
        let db = Workspace::open(dir.path(), false, today_date()).unwrap();
        db.set("startup", "Inbox").unwrap();
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        for (args, expected, review) in [
            (&["--demo"][..], Page::Inbox, false),
            (&["--demo", "--calendar"][..], Page::CalendarGrid, false),
            (
                &["--demo", "--calendar", "--review", "--find"][..],
                Page::Today,
                true,
            ),
        ] {
            let window = app.add_window(|w, cx| {
                Board::from_launch(db.clone(), vec![], vec![], parse(args), w, cx)
            });
            window
                .update(&mut app, |board, _, _| {
                    assert!(board.page == expected);
                    assert_eq!(board.selection.review, review);
                    assert_eq!(
                        matches!(board.editors.panel, Some(Panel::Search(None, _))),
                        review
                    );
                })
                .unwrap();
        }
    }

    #[test]
    fn board_demo_prefers_first_active_project_and_falls_back_to_navigation() {
        let board = |id, archived, template| Project {
            id,
            archived,
            template,
            name: String::new(),
            style: 0,
            favourite: false,
            columns: vec![],
        };
        let projects = [
            board(1, true, None),
            board(2, false, Some(vec![])),
            board(3, false, None),
            board(4, false, None),
        ];
        let launch = parse(&["--board-demo", "--settings"]);
        assert!(launch.initial_page(&projects[..2], None) == Page::Settings);
        assert!(launch.initial_page(&projects, None) == Page::Project(3));
        assert!(parse(&["--demo"]).initial_page(&projects, Some("Inbox")) == Page::Inbox);
        let review = parse(&["--board-demo", "--review"]);
        let expected = if cfg!(feature = "preview") {
            Page::Today
        } else {
            Page::Project(3)
        };
        assert!(review.initial_page(&projects, None) == expected);
    }

    #[test]
    fn preview_actions_require_both_feature_and_demo_but_width_only_requires_feature() {
        let flags = ["--find", "--review", "--preview", "--narrow", "--settings"];
        let personal = parse(&flags);
        assert!(!personal.find && !personal.review);
        assert!(personal.initial_page(&[], None) == Page::Settings);
        assert_eq!(personal.narrow, cfg!(feature = "preview"));
        let mut flags = flags.to_vec();
        flags.push("--demo");
        let demo = parse(&flags);
        assert_eq!(demo.find, cfg!(feature = "preview"));
        assert_eq!(demo.review, cfg!(feature = "preview"));
        #[cfg(all(target_os = "macos", feature = "preview"))]
        assert!(!personal.render && demo.render);
    }
}
