use super::*;
use gpui_kit::base::input;

actions!(
    horizons,
    [
        About,
        Settings,
        NewTask,
        NewInboxTask,
        NewBoard,
        SearchTasks,
        ToggleSidebar,
        Inbox,
        Horizons,
        Calendar,
        Completed,
        Day,
        Week,
        Month,
        Year,
        Agenda,
        GoToToday,
        KeyboardShortcuts,
        GettingStarted,
        ReportProblem
    ]
);

#[cfg(target_os = "macos")]
actions!(horizons, [Hide, HideOthers, ShowAll]);

pub(super) fn install(cx: &mut App) {
    #[cfg(target_os = "macos")]
    {
        cx.on_action(|_: &Hide, cx| cx.hide());
        cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
        cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
        cx.bind_keys([
            KeyBinding::new("cmd-h", Hide, None),
            KeyBinding::new("alt-cmd-h", HideOthers, None),
        ]);
    }
    // GPUI needs static key strings, so both platform spellings are literals.
    macro_rules! key {
        ($suffix:literal) => {
            if cfg!(target_os = "macos") {
                concat!("cmd-", $suffix)
            } else {
                concat!("ctrl-", $suffix)
            }
        };
    }
    let board = Some("HorizonsBoard");
    cx.bind_keys([
        KeyBinding::new(key!(","), Settings, board),
        KeyBinding::new(key!("n"), NewTask, board),
        KeyBinding::new(key!("shift-i"), NewInboxTask, board),
        KeyBinding::new(key!("f"), SearchTasks, board),
        KeyBinding::new(key!("b"), ToggleSidebar, board),
        KeyBinding::new(key!("1"), Inbox, board),
        KeyBinding::new(key!("2"), Day, board),
        KeyBinding::new(key!("3"), Horizons, board),
        KeyBinding::new(key!("4"), Calendar, board),
        KeyBinding::new(key!("5"), Completed, board),
        KeyBinding::new(key!("t"), GoToToday, board),
        // Input fields own their own undo/redo, including Ctrl+Y outside macOS.
        KeyBinding::new(key!("z"), input::Undo, Some("HorizonsBoard && !Input")),
    ]);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct MenuState {
    page: Page,
    sidebar: bool,
    #[cfg(target_os = "macos")]
    shortcut: Option<capture::Choice>,
}

impl MenuState {
    fn sidebar_title(self) -> &'static str {
        if self.sidebar {
            "Hide Sidebar"
        } else {
            "Show Sidebar"
        }
    }

    #[cfg(target_os = "macos")]
    fn capture_title(self) -> String {
        let keys = self.shortcut.map_or_else(
            || "Unavailable".into(),
            |choice| choice.label(capture::Platform::Mac),
        );
        format!("Quick Capture…    {keys}")
    }

    // GPUI 0.3.0 retains every registered menu action for the life of the app.
    // Keep the menu installed and patch only the native labels and checkmarks.
    #[cfg(target_os = "macos")]
    fn refresh(self, old: Self) {
        if self.sidebar != old.sidebar {
            update_item(old.sidebar_title(), self.sidebar_title(), false);
        }
        if self.shortcut != old.shortcut {
            update_item(&old.capture_title(), &self.capture_title(), false);
        }
        if self.page != old.page {
            for page in Page::PRIMARY
                .into_iter()
                .chain([Page::Completed])
                .chain(Page::CALENDAR)
            {
                if self.checked(page) != old.checked(page) {
                    update_item(page.title(), page.title(), self.checked(page));
                }
            }
        }
    }

    fn checked(self, page: Page) -> bool {
        if page == Page::CalendarGrid {
            self.page.parent() == page
        } else {
            self.page == page
        }
    }

    #[cfg(target_os = "macos")]
    fn mac_menus(self) -> Vec<Menu> {
        use MenuItem as M;
        let [file, edit, view, help] = self.common_menus();
        vec![
            Menu::new("Bearing").items([
                M::action("About Bearing", About),
                M::Separator,
                M::action("Settings…", Settings),
                M::Separator,
                // Carbon owns this global shortcut. A second key binding would fire twice.
                M::action(self.capture_title(), capture::QuickCapture),
                M::Separator,
                M::action("Hide Bearing", Hide),
                M::action("Hide Others", HideOthers),
                M::action("Show All", ShowAll),
                M::Separator,
                M::action("Quit Bearing", crate::Quit),
            ]),
            file,
            edit,
            view,
            help,
        ]
    }

    fn common_menus(self) -> [Menu; 4] {
        use MenuItem as M;
        let view = |page: Page, item: M| item.checked(self.checked(page));
        [
            Menu::new("File").items([
                M::action("New Task…", NewTask),
                M::action("New Backlog Task…", NewInboxTask),
                M::Separator,
                M::action("New Board…", NewBoard),
            ]),
            Menu::new("Edit").items([
                M::os_action("Undo", input::Undo, OsAction::Undo),
                M::os_action("Redo", input::Redo, OsAction::Redo),
                M::Separator,
                M::os_action("Cut", input::Cut, OsAction::Cut),
                M::os_action("Copy", input::Copy, OsAction::Copy),
                M::os_action("Paste", input::Paste, OsAction::Paste),
                M::os_action("Select All", input::SelectAll, OsAction::SelectAll),
                M::Separator,
                M::action("Search Tasks…", SearchTasks),
            ]),
            Menu::new("View").items([
                M::action(self.sidebar_title(), ToggleSidebar),
                M::Separator,
                view(Page::Inbox, M::action("Backlog", Inbox)),
                view(Page::Horizons, M::action("Horizons", Horizons)),
                view(Page::CalendarGrid, M::action("Calendar", Calendar)),
                view(Page::Completed, M::action("Completed", Completed)),
                M::Separator,
                M::submenu(Menu::new("Calendar View").items([
                    view(Page::Day, M::action("Day", Day)),
                    view(Page::Week, M::action("Week", Week)),
                    view(Page::Month, M::action("Month", Month)),
                    view(Page::Year, M::action("Year", Year)),
                    view(Page::Agenda, M::action("Agenda", Agenda)),
                ])),
                M::Separator,
                M::action("Go to Today", GoToToday),
            ]),
            Menu::new("Help").items([
                M::action("Keyboard Shortcuts    ?", KeyboardShortcuts),
                M::action("Getting Started", GettingStarted),
                M::action("Report a Problem…", ReportProblem),
            ]),
        ]
    }

    #[cfg(any(windows_menu, test))]
    fn windows_layout(self, available: impl Fn(&dyn Action) -> bool) -> Vec<Menu> {
        use MenuItem as M;
        fn validate(menu: &mut Menu, available: &impl Fn(&dyn Action) -> bool) {
            for item in &mut menu.items {
                match item {
                    M::Action {
                        action, disabled, ..
                    } => *disabled = !available(action.as_ref()),
                    M::Submenu(child) => {
                        validate(child, available);
                        child.disabled = child.items.iter().all(M::is_disabled);
                    }
                    _ => {}
                }
            }
        }
        let [mut file, edit, view, mut help] = self.common_menus();
        file.items.extend([
            M::Separator,
            M::action("Quick Capture…", capture::QuickCapture),
            M::Separator,
            M::action("Settings…", Settings),
        ]);
        help.items
            .extend([M::Separator, M::action("About Bearing", About)]);
        let mut menus = vec![file, edit, view, help];
        for menu in &mut menus {
            validate(menu, &available);
        }
        // Quit is global, outside the focus path. Alt+F4 belongs to the native window.
        menus[0]
            .items
            .extend([M::Separator, M::action("Exit", crate::Quit)]);
        menus
    }
}

#[cfg(all(target_os = "macos", not(test)))]
fn update_item(old: &str, new: &str, checked: bool) {
    use std::ffi::{CString, c_char};
    unsafe extern "C" {
        fn hz_update_menu_item(old: *const c_char, new: *const c_char, checked: bool);
    }
    let old = CString::new(old).unwrap();
    let new = CString::new(new).unwrap();
    // Render runs on the AppKit main thread. The titles are copied synchronously.
    unsafe { hz_update_menu_item(old.as_ptr(), new.as_ptr(), checked) }
}

#[cfg(all(test, target_os = "macos"))]
fn update_item(_: &str, _: &str, _: bool) {}

impl Board {
    fn current_menu_state(&self, w: &Window) -> MenuState {
        MenuState {
            page: self.page,
            sidebar: sidebar_visible(w, self.sidebar),
            #[cfg(target_os = "macos")]
            shortcut: capture::active_choice(),
        }
    }

    // Query the focus path before the popup takes focus, so Edit targets the active field.
    #[cfg(any(windows_menu, all(test, feature = "preview")))]
    pub(super) fn windows_menus(&self, w: &Window, cx: &App) -> Vec<Menu> {
        self.current_menu_state(w)
            .windows_layout(|action| w.is_action_available(action, cx))
    }

    pub(super) fn with_menu(&mut self, root: Div, w: &Window, cx: &mut Context<Self>) -> Div {
        let wide = view_size(w).width >= px(SIDEBAR_MIN);
        #[cfg(target_os = "macos")]
        {
            let state = self.current_menu_state(w);
            match self.menu_state.replace(state) {
                None => cx.set_menus(state.mac_menus()),
                Some(old) if old != state => state.refresh(old),
                _ => {}
            }
        }
        let root = root.on_action(cx.listener(|b, _: &About, w, cx| b.show_about(w, cx)));
        // Holding Alt underlines the menu headings. GPUI only reports it on the focus path.
        #[cfg(windows_menu)]
        let root = root.on_modifiers_changed(cx.listener(|_, _, _, cx| cx.notify()));
        // GPUI uses listeners on the focus path for native menu validation.
        if self.busy()
            || self.editors.panel().is_some()
            || self.editors.full.is_some()
            || self.editors.note_editor.is_some()
        {
            return root;
        }
        let mut root = root.key_context("HorizonsBoard");
        if self.planner.can_undo() && self.focus.is_focused(w) {
            root = root.on_action(cx.listener(|b, _: &input::Undo, _, cx| b.undo_last(cx)));
        }
        if self.page.can_go_to_today() {
            root = root.on_action(cx.listener(|b, _: &GoToToday, w, cx| b.go_to_today(w, cx)));
        }
        if wide {
            root = root.on_action(cx.listener(|b, _: &ToggleSidebar, _, cx| {
                b.selection.help = false;
                b.sidebar = !b.sidebar;
                cx.notify();
            }));
        }
        macro_rules! navigate {
            ($action:ty, $page:ident) => {
                root = root.on_action(
                    cx.listener(|b, _: &$action, w, cx| b.navigate_to(Page::$page, w, cx)),
                );
            };
        }
        navigate!(Settings, Settings);
        navigate!(Inbox, Inbox);
        navigate!(Horizons, Horizons);
        navigate!(Calendar, CalendarGrid);
        navigate!(Completed, Completed);
        navigate!(Day, Day);
        navigate!(Week, Week);
        navigate!(Month, Month);
        navigate!(Year, Year);
        navigate!(Agenda, Agenda);
        root.on_action(cx.listener(|b, _: &NewTask, w, cx| b.start_task(w, cx)))
            .on_action(cx.listener(|b, _: &NewInboxTask, w, cx| b.start_inbox_task(w, cx)))
            .on_action(cx.listener(|b, _: &SearchTasks, w, cx| b.start_search(w, cx)))
            .on_action(cx.listener(|b, _: &NewBoard, w, cx| {
                b.new_board(
                    String::new(),
                    Default::default(),
                    point(px(80.), px(80.)),
                    w,
                    cx,
                )
            }))
            .on_action(cx.listener(|b, _: &KeyboardShortcuts, _, cx| {
                b.selection.help = !b.selection.help;
                cx.notify();
            }))
            .on_action(cx.listener(|b, _: &GettingStarted, w, cx| b.show_getting_started(w, cx)))
            .on_action(cx.listener(|b, _: &ReportProblem, w, cx| b.open_problem_report(w, cx)))
    }
}

#[cfg(all(test, target_os = "macos"))]
#[core::prelude::v1::test]
fn menu_labels_and_checks_follow_the_active_view() {
    let menus = MenuState {
        page: Page::Month,
        sidebar: false,
        shortcut: Some(capture::Choice::Off),
    }
    .mac_menus();
    assert_eq!(
        menus.iter().map(|m| m.name.as_ref()).collect::<Vec<&str>>(),
        ["Bearing", "File", "Edit", "View", "Help"]
    );
    let checked = |m: &Menu, label: &str| {
        m.items
            .iter()
            .any(|item| matches!(item, MenuItem::Action {name,checked:true,..} if name == label))
    };
    let view = &menus[3];
    assert!(checked(view, "Calendar"));
    assert!(matches!(&view.items[0], MenuItem::Action{name,..} if name == "Show Sidebar"));
    assert!(
        view.items
            .iter()
            .any(|item| matches!(item, MenuItem::Submenu(m) if checked(m,"Month")))
    );
    assert!(
        menus[0]
            .items
            .iter()
            .any(|item| matches!(item, MenuItem::Action{name,..} if name.ends_with("Off")))
    );
}

#[cfg(test)]
#[core::prelude::v1::test]
fn windows_layout_respects_action_availability_and_calendar_selection() {
    let state = MenuState {
        page: Page::Month,
        sidebar: true,
        #[cfg(target_os = "macos")]
        shortcut: Some(capture::Choice::Off),
    };
    let menus = state.windows_layout(|action| {
        action.as_any().is::<input::Copy>() || action.as_any().is::<About>()
    });
    assert_eq!(
        menus.iter().map(|m| m.name.as_ref()).collect::<Vec<&str>>(),
        ["File", "Edit", "View", "Help"]
    );
    let enabled = |menu: &Menu, label: &str| {
        menu.items
            .iter()
            .find_map(|item| match item {
                MenuItem::Action { name, disabled, .. } if name == label => Some(!disabled),
                _ => None,
            })
            .expect("missing command")
    };
    assert!(!enabled(&menus[0], "Settings…"));
    assert!(enabled(&menus[0], "Exit"));
    assert!(enabled(&menus[1], "Copy"));
    assert!(!enabled(&menus[1], "Paste"));
    assert!(enabled(&menus[3], "About Bearing"));
    let calendar = menus[2]
        .items
        .iter()
        .find_map(|item| match item {
            MenuItem::Submenu(child) if child.name == "Calendar View" => Some(child),
            _ => None,
        })
        .expect("missing Calendar View");
    assert!(calendar.disabled);
    assert!(!enabled(calendar, "Month"));
    assert!(calendar.items.iter().any(|item| {
        matches!(item, MenuItem::Action { name, checked: true, .. } if name == "Month")
    }));
}

#[cfg(all(test, any(not(target_os = "macos"), feature = "preview")))]
#[core::prelude::v1::test]
fn menu_and_shortcuts_preserve_drafts_and_respect_editor_focus() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(dir.path(), false, day).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    draw(cx);
    let press = |cx: &mut VisualTestContext, suffix: &str| {
        let modifier = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        cx.simulate_keystrokes(&format!("{modifier}-{suffix}"));
    };
    press(cx, "1");
    draw(cx);
    cx.update(|w, cx| {
        assert!(board.read(cx).page == Page::Inbox);
        board
            .read(cx)
            .capture
            .clone()
            .update(cx, |f, cx| f.set_value("Draft", w, cx));
        assert!(!w.is_action_available(&GoToToday, cx));
    });
    for (key, page) in [
        ("2", Page::Day),
        ("3", Page::Horizons),
        ("4", Page::CalendarGrid),
        ("5", Page::Completed),
        (",", Page::Settings),
    ] {
        press(cx, key);
        draw(cx);
        cx.update(|_, cx| assert!(board.read(cx).page == page, "{key}"));
    }
    cx.dispatch_action(Month);
    draw(cx);
    cx.update(|w, cx| {
        assert!(board.read(cx).page == Page::Month);
        assert!(w.is_action_available(&GoToToday, cx));
        board.update(cx, |b, _| b.selected = day - Duration::days(100));
    });
    press(cx, "t");
    draw(cx);
    cx.update(|_, cx| assert_eq!(board.read(cx).selected, day));
    cx.dispatch_action(Inbox);
    draw(cx);
    cx.update(|_, cx| assert_eq!(board.read(cx).capture.read(cx).value(), "Draft"));
    press(cx, "n");
    draw(cx);
    cx.update(|w, cx| {
        assert!(board.read(cx).editors.panel().is_some());
        assert!(!w.is_action_available(&Calendar, cx));
        let menus = board.read(cx).windows_menus(w, cx);
        assert!(menus[2].items.iter().any(
            |item| matches!(item, MenuItem::Action{name,disabled:true,..} if name == "Calendar")
        ));
        assert!(menus[1].items.iter().any(
            |item| matches!(item, MenuItem::Action{name,disabled:false,..} if name == "Select All")
        ));
    });
    press(cx, "4");
    draw(cx);
    cx.update(|_, cx| assert!(board.read(cx).page == Page::Inbox));
}
