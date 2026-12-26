#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod board;
mod calendar_preferences;
#[cfg(target_os = "macos")]
mod cli_install;
mod cloud_auth;
mod cloud_calendar;
mod email;
#[cfg(all(target_os = "macos", feature = "eventkit"))]
mod eventkit;
mod external;
#[cfg(target_os = "macos")]
mod notifications;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod promises;
mod report;
mod sync_client;
mod updates;

use bearing_core::{Workspace, application, domain, reader};
use board::launch::Profile;
use gpui_kit::*;

actions!(horizons, [Quit]);

assets::icon_assets!(TaskDetailIcons, [Tag, ListPlus]);

struct BearingAssets;

impl AssetSource for BearingAssets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if let Some(icon) = TaskDetailIcons.load(path)? {
            return Ok(Some(icon));
        }
        assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let mut icons = assets::Assets.list(path)?;
        icons.extend(TaskDetailIcons.list(path)?);
        Ok(icons)
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn task_detail_icons_are_embedded() {
    for name in [
        "tag",
        "list-plus",
        "close",
        "maximize",
        "calendar",
        "ellipsis",
        "star",
        "star-fill",
    ] {
        let path = format!("icons/{name}.svg");
        assert!(BearingAssets.load(&path).unwrap().is_some(), "{path}");
    }
}

fn main() -> Result<(), String> {
    #[cfg(all(target_os = "macos", feature = "preview"))]
    let (launch, output) = board::launch::capture_args(std::env::args().skip(1))?;
    #[cfg(not(all(target_os = "macos", feature = "preview")))]
    let launch = board::launch::Launch::parse(std::env::args().skip(1));
    let board_demo = launch.profile == Profile::BoardDemo;
    let base = dirs::data_local_dir().ok_or("Cannot find application data directory")?;
    let dir = launch.profile.directory(&base);
    Workspace::set_app_data_dir(dir.clone()).map_err(|e| e.to_string())?;
    report::Log::in_dir(&dir).record_panics();
    let day = board::today_date();
    let db =
        Workspace::open(&dir, launch.profile == Profile::Demo, day).map_err(|e| e.to_string())?;
    // Check the pre-migration version observed under the profile lock.
    if board_demo && db.schema_version_at_open() == 0 {
        board::seed_board_demo(&db, day).map_err(|e| e.to_string())?;
    }
    let backup_error = db.daily().err();
    let (items, projects) = db.read_snapshot(true).map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    if launch.profile == Profile::Personal {
        notifications::install();
    }
    gpui_kit::application()
        .with_assets(BearingAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            gpui_kit::init(cx);
            let id = "com.woodwm.horizons";
            cx.set_app_identity(id, "Bearing");
            #[cfg(not(target_os = "windows"))]
            cx.bind_keys([
                KeyBinding::new("cmd-q", Quit, None),
                KeyBinding::new("cmd-w", Quit, None),
            ]);
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            cx.set_menus(vec![
                Menu::new("Bearing").items([MenuItem::action("Quit Bearing", Quit)]),
            ]);
            // Bearing draws the title bar. It shares its row with the toolbar.
            let base = gpui_kit::component::TitleBar::window_options();
            // Linux also puts a shadow margin of 20 px on each side inside the window.
            // Wayland leaves it out of the smallest size, and X11 counts it.
            #[cfg(target_os = "linux")]
            let (shadow, min_shadow) = (
                px(40.),
                px(if guess_compositor() == "X11" { 40. } else { 0. }),
            );
            #[cfg(not(target_os = "linux"))]
            let (shadow, min_shadow) = (px(0.), px(0.));
            let options = WindowOptions {
                app_id: Some(id.into()),
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    if launch.narrow {
                        size(px(560.) + shadow, px(680.) + shadow)
                    } else {
                        size(px(1180.) + shadow, px(680.) + shadow)
                    },
                    cx,
                ))),
                window_min_size: Some(size(px(480.) + min_shadow, px(440.) + min_shadow)),
                // Only Linux heeds this. X11 without a compositor keeps its own title bar.
                window_decorations: Some(WindowDecorations::Client),
                titlebar: Some(TitlebarOptions {
                    title: Some(launch.profile.window_title().into()),
                    // Centres the macOS window buttons in the 44 px row.
                    traffic_light_position: Some(point(px(14.), px(14.))),
                    ..base.titlebar.unwrap_or_default()
                }),
                ..base
            };
            let opening = gpui_kit::open_window(options, cx, move |window, cx| {
                // This is a single-window app. Quit while the native view is still
                // alive so AppKit can detach its nextResponder observers safely.
                let board = cx.new(|cx| {
                    let mut board =
                        board::Board::from_launch(db, items, projects, launch, window, cx);
                    // Fixed-clock renders have no clients and use deeply nested
                    // temporary homes that can exceed the Unix socket path limit.
                    #[cfg(all(target_os = "macos", feature = "preview"))]
                    let capture = board::is_capture();
                    #[cfg(not(all(target_os = "macos", feature = "preview")))]
                    let capture = false;
                    if !board_demo && !capture {
                        board.start_ipc(&dir, cx);
                        board.start_updates(cx);
                        board.start_reminders(cx);
                    }
                    if !capture {
                        board.start_sync(&dir, window, cx);
                    }
                    if let Some(error) = backup_error {
                        board.record_problem(report::Operation::Backup, Some(error.kind()));
                        board.error = Some(format!("Backup failed: {error}"));
                    }
                    board
                });
                let close = board.downgrade();
                cx.on_action(move |_: &Quit, cx| {
                    if close.update(cx, |b, cx| b.can_quit(cx)).unwrap_or(true) {
                        cx.quit()
                    }
                });
                let close = board.downgrade();
                window.on_window_should_close(cx, move |_, cx| {
                    if close.update(cx, |b, cx| b.can_quit(cx)).unwrap_or(true) {
                        cx.quit()
                    }
                    false
                });
                #[cfg(any(target_os = "macos", target_os = "windows"))]
                promises::install(window, cx, board.downgrade());
                board::capture::install(cx, board.downgrade());
                #[cfg(all(target_os = "macos", feature = "preview"))]
                if launch.render && std::env::var_os("BEARING_TRACE").is_some() {
                    board::performance::start(board.clone(), window);
                } else if launch.render {
                    window.on_next_frame(move |window, _| {
                        window.on_next_frame(move |window, cx| {
                            let image = window.render_to_image().expect("render board");
                            image.save(output).expect("save preview");
                            cx.quit();
                        });
                    });
                }
                board
            });
            cx.spawn(async move |cx| {
                opening.await.expect("open Bearing window");
                cx.update(|cx| cx.activate(true));
            })
            .detach();
        });
    Ok(())
}
