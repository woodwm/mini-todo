use super::*;
use std::path::PathBuf;
use store::recovery as data;

#[derive(Default)]
pub(super) struct Tools {
    trash: Vec<(i64, String)>,
    files: Vec<PathBuf>,
    startup: String,
    daily: bool,
    backup_day: Option<NaiveDate>,
    backing_up: bool,
    note: String,
}
enum Job {
    Backup,
    Export,
    Restore(PathBuf),
}
fn backup_label(path: &std::path::Path) -> String {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    if let Some((date, kind)) = name.get(..26).zip(name.get(27..))
        && let Ok(stamp) = chrono::NaiveDateTime::parse_from_str(date, "%Y-%m-%d %H-%M-%S%.f")
    {
        return format!("{} · {kind}", stamp.format("%-d %b %Y, %H:%M:%S"));
    }
    name.into_owned()
}

impl Board {
    pub(super) fn daily_backup(&mut self, cx: &mut Context<Self>) {
        let day = today_date();
        if self.tools.backing_up || self.tools.backup_day == Some(day) || self.busy {
            return;
        }
        self.tools.backing_up = true;
        let db = self.db.clone();
        let task = cx
            .background_executor()
            .spawn(async move { data::daily(&db) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |board, cx| {
                board.tools.backing_up = false;
                if let Err(e) = result {
                    board.error = Some(format!("Backup failed: {e}"));
                } else {
                    board.tools.backup_day = Some(day);
                    if board
                        .error
                        .as_deref()
                        .is_some_and(|e| e.starts_with("Backup failed:"))
                    {
                        board.error = None;
                    }
                }
                if board.page == Page::Settings {
                    board.refresh_tools();
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(crate) fn can_quit(&mut self, cx: &mut Context<Self>) -> bool {
        if self.busy {
            self.error = Some("Please wait for saving to finish, then quit again.".into());
            cx.notify();
            return false;
        }
        self.flush_document(cx)
    }
    pub(super) fn refresh_tools(&mut self) {
        self.tools.trash = data::trash(&self.db).unwrap_or_else(|e| {
            self.error = Some(e.to_string());
            vec![]
        });
        self.tools.files = data::snapshots(&self.db).unwrap_or_else(|e| {
            self.error = Some(e);
            vec![]
        });
        self.tools.startup =
            data::preference(&self.db, "startup").unwrap_or_else(|| "Horizons".into());
        self.tools.daily = data::preference(&self.db, "daily").as_deref() != Some("off");
    }
    fn preference(&mut self, key: &str, value: &str, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.error = data::set(&self.db, key, value).err().map(|e| e.to_string());
        self.refresh_tools();
        if key == "daily" && self.tools.daily {
            self.tools.backup_day = None;
            self.daily_backup(cx);
        }
        cx.notify()
    }
    fn run_job(&mut self, job: Job, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.panel = None;
        self.error = None;
        self.tools.note = "Working…".into();
        let db = self.db.clone();
        let task = cx.background_executor().spawn(async move {
            match job {
                Job::Backup => {
                    data::snapshot(&db, "manual").map(|_| ("Backup created.".to_string(), None))
                }
                Job::Export => {
                    data::export(&db).map(|dir| (format!("Exported to {}", dir.display()), None))
                }
                Job::Restore(file) => data::restore(&db, &file).and_then(|_| {
                    let items = store::load(&db).map_err(|e| e.to_string())?;
                    let projects = store::load_projects(&db).map_err(|e| e.to_string())?;
                    Ok((
                        "Restored. Your previous data is in a safety backup.".to_string(),
                        Some((items, projects)),
                    ))
                }),
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                b.busy = false;
                match result {
                    Ok((message, reload)) => {
                        if let Some((items, projects)) = reload {
                            b.items = items;
                            b.projects = projects;
                            b.undo.clear();
                            b.lists.clear();
                            b.adding_card = None;
                            b.inline = None;
                        }
                        b.tools.note = message;
                    }
                    Err(e) => b.tools.note = format!("Could not complete operation. {e}"),
                }
                b.refresh_tools();
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn confirm_restore(
        &self,
        file: &std::path::Path,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let path = file.to_owned();
        div().flex().flex_col().gap_3().child("Restore this backup?")
        .child(backup_label(&path))
        .child("Replaces tasks, boards, Trash and settings in this profile. Undo history will be cleared. A safety copy is made first.")
        .child(self.action("Cancel",p,cx,|b,_,cx|{b.panel=None;cx.notify()}))
        .child(self.action("Restore backup",p,cx,move|b,_,cx|b.run_job(Job::Restore(path.clone()),cx)).text_color(p.accent))
    }
    pub(super) fn tools_page(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let heading = |text: &'static str| {
            div()
                .font_family("Georgia")
                .text_size(px(23.))
                .mt_4()
                .mb_2()
                .child(text)
        };
        let body = div().w_full().max_w(px(720.)).pb_6().text_sm();
        let body = if self.page == Page::Trash {
            body.child(heading("Deleted tasks"))
                .child(div().text_color(p.muted).mb_3().child(
                    "Restore a task to its previous period. Tasks stay here until restored.",
                ))
                .when(self.tools.trash.is_empty(), |s| s.child("Trash is empty."))
                .children(self.tools.trash.iter().map(|(id, title)| {
                    let id = *id;
                    div()
                        .flex()
                        .items_center()
                        .py_2()
                        .border_b_1()
                        .border_color(p.line)
                        .child(div().flex_1().child(title.clone()))
                        .child(
                            div()
                                .id(("recover", id as u64))
                                .p_2()
                                .text_color(p.accent)
                                .cursor_pointer()
                                .child("Restore")
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    b.write(Change::Restore(id, vec![]), cx)
                                })),
                        )
                }))
        } else {
            let daily = self.tools.daily;
            body.child(heading("Open Horizons to"))
            .child(div().flex().gap_2().children(["Horizons","Today","Inbox"].into_iter().map(|name|{
                self.action(name,p,cx,move|b,_,cx|b.preference("startup",name,cx)).when(self.tools.startup==name,|s|s.bg(p.wash).text_color(p.accent))
            })))
            .child(heading("Backups and recovery"))
            .child(div().text_color(p.muted).mb_2().child("Local copies for this profile. Keep the latest seven daily backups and all manual and safety copies."))
            .child(div().flex().flex_wrap().gap_2()
                .child(self.action(if daily{"✓ Daily backups"}else{"Enable daily backups"},p,cx,move|b,_,cx|b.preference("daily",if daily{"off"}else{"on"},cx)).text_color(p.accent))
                .child(self.action("Back up now",p,cx,|b,_,cx|b.run_job(Job::Backup,cx)).bg(p.wash))
                .child(self.action("Open folder",p,cx,|b,_,cx|{
                    if let Ok(dir)=data::directory(&b.db) && let Ok(url)=url::Url::from_directory_path(dir){cx.open_url(url.as_str())}
                })))
            .child(heading("Export tasks"))
            .child(self.action("Export Markdown, CSV and JSON",p,cx,|b,_,cx|b.run_job(Job::Export,cx)).text_color(p.accent))
            .child(div().my_2().text_color(p.accent).child(self.tools.note.clone()))
            .child(heading("Available backups"))
            .when(self.tools.files.is_empty(),|s|s.child("No backups yet."))
            .children(self.tools.files.iter().enumerate().map(|(idx,file)|{
                let path=file.clone();
                div().flex().items_center().py_2().border_b_1().border_color(p.line)
                .child(div().flex_1().child(backup_label(&path)))
                .child(div().id(("restore-copy",idx)).p_2().text_color(p.accent).cursor_pointer().child("Restore…")
                .on_click(cx.listener(move|b,e:&ClickEvent,_,cx|b.open(Panel::RestoreBackup(path.clone()),e.position(),cx))))
            }))
        };
        div()
            .id("profile-tools")
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .child(div().flex().flex_col().items_center().p_5().child(body))
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn backup_retries_even_after_render_advanced_the_day() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Arc::new(store::open(dir.path(), false, day).unwrap());
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), vec![], vec![], true, w, cx));
    let path = dir.path().join("Snapshots");
    std::fs::write(&path, "unavailable").unwrap();
    win.update(&mut app, |b, _, cx| {
        b.last_day = day;
        b.tools.backup_day = Some(day - Duration::days(1));
        b.daily_backup(cx);
        assert!(b.tools.backing_up);
    })
    .unwrap();
    app.run_until_parked();
    std::fs::remove_file(path).unwrap();
    win.update(&mut app, |b, _, cx| {
        assert!(!b.tools.backing_up);
        assert_ne!(b.tools.backup_day, Some(day));
        b.daily_backup(cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        assert_eq!(b.tools.backup_day, Some(day));
        assert!(b.error.is_none());
        b.daily_backup(cx);
        assert!(!b.tools.backing_up);
    })
    .unwrap();
    assert_eq!(data::snapshots(&db).unwrap().len(), 1);
}
