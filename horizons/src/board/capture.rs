//! Quick Capture saves a task without touching the board's inline fields, popovers or
//! full-window document. macOS shows a native panel. Windows and Linux open a small window.
use super::*;

actions!(horizons, [QuickCapture]);

/// Reports the result of a save to whichever capture surface asked for it.
pub(super) type Finish = Box<dyn FnOnce(Option<&str>, &mut App)>;

mod global;
#[cfg(target_os = "macos")]
mod native;
mod recorder;
mod shortcut;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod wayland;
#[cfg(target_os = "windows")]
mod win32;
// Tests on macOS also build the Windows and Linux window.
#[cfg(any(not(target_os = "macos"), all(test, feature = "preview")))]
mod window;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod x11;

#[cfg(not(target_os = "macos"))]
pub(crate) use global::install;
#[cfg(target_os = "macos")]
pub(crate) use native::install;

#[cfg(target_os = "macos")]
pub(super) use global::active_choice;
pub(super) use global::shortcut_label;
pub(super) use recorder::{Focus, Recorder};
#[cfg(target_os = "macos")]
pub(super) use shortcut::{Choice, Platform};
#[cfg(not(target_os = "macos"))]
use shortcut::{Choice, Platform};
use shortcut::{Key, Mods, Shortcut};

impl Board {
    /// The boards Quick Capture offers. Archived boards and templates are left out.
    fn capture_boards(&self) -> impl Iterator<Item = &Project> {
        self.planner
            .projects()
            .iter()
            .filter(|p| !p.archived && p.template.is_none())
    }

    fn quick_capture(
        &mut self,
        title: String,
        project: Option<i64>,
        finish: Finish,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let title = crate::application::document::task_title(&title)?.to_owned();
        if self.busy() {
            return Err("Bearing is saving. Try again in a moment.");
        }
        if let Some(id) = project
            && !self.capture_boards().any(|p| p.id == id)
        {
            return Err("That board is unavailable. Choose another board.");
        }
        if !self.flush_before(cx, |_, _, _| {}) {
            return Err("Finish editing the current task in Bearing first.");
        }
        let change = Change::Create {
            title,
            place: Placement::new(Horizon::Inbox, today_date()),
            parent: None,
            schedule: Schedule::default(),
            project: project.map(|id| {
                Assignment {
                    project: ProjectId(id),
                    column: None,
                }
                .target()
            }),
        };
        self.submit(change, Some(finish), cx);
        Ok(())
    }
}

#[cfg(all(test, any(windows_menu, all(target_os = "macos", feature = "preview"))))]
#[::core::prelude::v1::test]
fn capture_preserves_drafts_and_can_be_undone() {
    let mut app = TestAppContext::single();
    let dir = tempfile::tempdir().unwrap();
    let db = Workspace::open(dir.path(), false, today_date()).unwrap();
    let saved = db
        .commit(Change::Project(42, Some("Writing".into())))
        .unwrap();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), vec![], saved.projects, false, w, cx));
    let ignore = || -> Finish { Box::new(|_, _| {}) };
    win.update(&mut app, |b, w, cx| {
        b.capture.update(cx, |f, cx| f.set_value("Draft", w, cx));
        b.search(None, point(px(50.), px(50.)), w, cx);
        for invalid in ["", "　 ", "a\0b"] {
            assert!(b.quick_capture(invalid.into(), None, ignore(), cx).is_err());
        }
        assert!(
            b.quick_capture("Task".into(), Some(88), ignore(), cx)
                .is_err()
        );
        b.quick_capture("　Report 日本語　".into(), Some(42), ignore(), cx)
            .unwrap();
        assert!(
            b.quick_capture("Duplicate".into(), None, ignore(), cx)
                .is_err()
        );
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        assert!(matches!(b.editors.panel, Some(Panel::Search(..))));
        assert_eq!(b.capture.read(cx).value().as_ref(), "Draft");
        assert_eq!(b.planner.items().len(), 1);
        assert_eq!(b.planner.items()[0].title, "Report 日本語");
        assert_eq!(b.planner.items()[0].project, Some(42));
        assert_eq!(
            b.planner.items()[0].column,
            Some(b.planner.projects()[0].columns[0].id)
        );
        assert_eq!(b.planner.items()[0].lane, Horizon::Inbox);
        assert_eq!(b.planner.items()[0].period, None);
        b.editors.panel = None;
        b.undo_last(cx);
    })
    .unwrap();
    app.run_until_parked();
    assert!(db.load().unwrap().is_empty());
}
