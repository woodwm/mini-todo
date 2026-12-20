#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod board;
mod calendar_preferences;
mod email;
#[cfg(all(target_os = "macos", feature = "eventkit"))]
mod eventkit;
mod external;
#[cfg(target_os = "macos")]
mod promises;

use chrono::Local;
use gpui_kit::*;
use horizons_core::{application, domain, reader, store};
use mini_todo_core::db::paths;
use std::sync::Arc;

actions!(horizons, [Quit]);

fn main() -> Result<(), String> {
    let board_demo = std::env::args().any(|arg| arg == "--board-demo");
    let demo = board_demo || std::env::args().any(|arg| arg == "--demo");
    let base = dirs::data_local_dir().ok_or("Cannot find application data directory")?;
    let dir = if board_demo {
        base.join("Horizons").join("BoardDemo")
    } else {
        store::profile(&base, demo)
    };
    paths::set_app_data_dir(dir.clone())?;
    let day = Local::now().date_naive();
    let db =
        Arc::new(store::open_profile(&dir, demo && !board_demo, day).map_err(|e| e.to_string())?);
    // Check the pre-migration version observed under the profile lock.
    if board_demo && db.schema_version_at_open() == 0 {
        board::seed_board_demo(&db, day).map_err(|e| e.to_string())?;
    }
    let backup_error = store::recovery::daily(&db).err();
    let projects = store::load_projects(&db).map_err(|e| e.to_string())?;
    let items = store::load(&db).map_err(|e| e.to_string())?;
    gpui_kit::application()
        .with_assets(assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            gpui_kit::init(cx);
            let id = "com.woodwm.horizons";
            cx.set_app_identity(id, "Horizons");
            #[cfg(not(target_os = "windows"))]
            cx.bind_keys([
                KeyBinding::new("cmd-q", Quit, None),
                KeyBinding::new("cmd-w", Quit, None),
            ]);
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            cx.set_menus(vec![
                Menu::new("Horizons").items([MenuItem::action("Quit Horizons", Quit)]),
            ]);
            #[cfg(windows_menu)]
            let base = gpui_kit::component::TitleBar::window_options();
            #[cfg(not(windows_menu))]
            let base = WindowOptions::default();
            let options = WindowOptions {
                app_id: Some(id.into()),
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    if cfg!(feature = "preview") && std::env::args().any(|a| a == "--narrow") {
                        size(px(560.), px(680.))
                    } else {
                        size(px(1180.), px(680.))
                    },
                    cx,
                ))),
                window_min_size: Some(size(px(480.), px(440.))),
                titlebar: Some(TitlebarOptions {
                    title: Some(
                        if demo {
                            "Horizons — Demo"
                        } else {
                            "Horizons"
                        }
                        .into(),
                    ),
                    ..base.titlebar.unwrap_or_default()
                }),
                ..base
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                // This is a single-window app. Quit while the native view is still
                // alive so AppKit can detach its nextResponder observers safely.
                let board = cx.new(|cx| {
                    let mut board = board::Board::new(db, items, projects, demo, window, cx);
                    if !board_demo {
                        board.start_ipc(&dir, cx);
                    }
                    if let Some(error) = backup_error {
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
                #[cfg(target_os = "macos")]
                promises::install(window, cx, board.downgrade());
                #[cfg(target_os = "macos")]
                board::capture::install(cx, board.downgrade());
                #[cfg(all(target_os = "macos", feature = "preview"))]
                if demo && std::env::args().any(|arg| arg == "--preview") {
                    window.on_next_frame(|window, _| {
                        window.on_next_frame(|window, cx| {
                            let image = window.render_to_image().expect("render board");
                            image.save("target/preview.png").expect("save preview");
                            cx.quit();
                        });
                    });
                }
                board
            })
            .expect("open Horizons window");
            cx.activate(true);
        });
    Ok(())
}
