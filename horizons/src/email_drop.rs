use super::*;

#[derive(Clone, Copy)]
pub(super) enum Destination {
    Inbox,
    At(Placement),
    Board(i64, Option<i64>),
    Hour(NaiveDate, Option<u16>),
}

impl Destination {
    fn create(self, email: crate::domain::Email) -> Change {
        let inbox = Placement::new(Horizon::Inbox, today_date());
        let mut schedule = Schedule::default();
        let mut project = None;
        let place = match self {
            Self::Inbox => inbox,
            Self::At(place) => place,
            Self::Board(id, col) => {
                project = Some((id, col));
                inbox
            }
            Self::Hour(day, start) => {
                schedule.block = start.map(|s| (s, (s + 60).min(1440)));
                Placement::new(Horizon::Today, day)
            }
        };
        Change::Email(email, place, schedule, project)
    }
}

pub(super) trait EmailDrop: Sized {
    fn email_drop(self, target: Destination, p: Palette, cx: &mut Context<Board>) -> Self;
}

impl EmailDrop for Stateful<Div> {
    fn email_drop(self, target: Destination, p: Palette, cx: &mut Context<Board>) -> Self {
        self.drag_over::<ExternalPaths>(move |s, _, _, _| {
            s.bg(p.wash).border_1().border_color(p.accent)
        })
        .on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
            this.import_email(paths, target, cx)
        }))
    }
}

impl Board {
    fn import_email(&mut self, paths: &ExternalPaths, target: Destination, cx: &mut Context<Self>) {
        if self.busy || self.panel.is_some() || self.full.is_some() {
            self.error = Some("Finish editing or saving before dropping email.".into());
            cx.notify();
            return;
        }
        let executor = cx.background_executor().clone();
        let job = match paths.paths() {
            [path] => {
                let path = path.clone();
                executor.spawn(async move { crate::email::read(&path) })
            }
            #[cfg(target_os = "macos")]
            [] if self.promised_email.is_some() => {
                let delivery = self.promised_email.take().unwrap();
                let timeout = executor.timer(std::time::Duration::from_secs(30));
                let pending = delivery.clone();
                executor
                    .spawn(async move {
                        timeout.await;
                        pending.close();
                    })
                    .detach();
                executor.spawn(async move {
                    delivery.recv().await.unwrap_or(Err(
                        "Outlook did not deliver the email. Try dropping an .eml file from Finder.",
                    ))
                })
            }
            _ => {
                self.error = Some("Drop one email at a time.".into());
                cx.notify();
                return;
            }
        };
        self.error = None;
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(email) => this.write(target.create(email), cx),
                    Err(error) => {
                        this.error = Some(error.into());
                        cx.notify()
                    }
                }
            });
        })
        .detach();
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn drop_into_inbox_and_undo() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("Review.EML");
    std::fs::write(
        &file,
        "Subject: Review\r\nFrom: a@example.org\r\n\r\nRead the draft.",
    )
    .unwrap();
    let db = Arc::new(store::open(root.path(), false, today_date()).unwrap());
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let window = app.add_window(|w, cx| {
        let mut b = Board::new(db.clone(), vec![], vec![], false, w, cx);
        b.page = Page::Inbox;
        b
    });
    app.update_window(window.into(), |_, w, cx| {
        w.draw(cx).clear(cx);
        let size = w.viewport_size();
        let position = point(size.width / 2., size.height * 0.65);
        w.dispatch_event(
            PlatformInput::FileDrop(FileDropEvent::Entered {
                position,
                paths: ExternalPaths([file.clone()].into_iter().collect()),
            }),
            cx,
        );
        w.dispatch_event(
            PlatformInput::FileDrop(FileDropEvent::Submit { position }),
            cx,
        );
    })
    .unwrap();
    app.run_until_parked();
    let items = store::load(&db).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].lane, Horizon::Inbox);
    assert_eq!(items[0].title, "Review");
    assert!(items[0].notes.contains("Read the draft."));
    window
        .update(&mut app, |board, _, cx| board.undo_last(cx))
        .unwrap();
    app.run_until_parked();
    assert!(store::load(&db).unwrap().is_empty());
    assert!(file.exists());
}

#[cfg(all(test, target_os = "macos"))]
#[core::prelude::v1::test]
fn destinations_are_atomic() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = store::open(root.path(), false, day).unwrap();
    let save = |target: Destination| {
        store::commit(
            &db,
            target.create(crate::domain::Email {
                title: "Review".into(),
                notes: "Text".into(),
            }),
        )
    };
    assert!(save(Destination::Board(-1, None)).is_err());
    assert!(store::load(&db).unwrap().is_empty());
    store::commit(&db, Change::Project(11, Some("Research".into()))).unwrap();
    let board = save(Destination::Board(11, Some(0))).unwrap();
    assert_eq!(board.items[0].project, Some(11));
    assert_eq!(board.items[0].column, Some(0));
    let id = board.items[0].id;
    store::commit(
        &db,
        Change::Details(id, "Edited".into(), "Personal notes".into(), "".into()),
    )
    .unwrap();
    assert_eq!(store::load(&db).unwrap()[0].notes, "Personal notes");
    let place = Placement::new(Horizon::Week, day);
    let week = save(Destination::At(place)).unwrap();
    assert!(place.matches(&week.items[1]));
    let timed = save(Destination::Hour(day, Some(1410))).unwrap();
    assert_eq!(timed.items[2].schedule.block, Some((1410, 1440)));
    assert_eq!(timed.items[2].notes, "Text");
}
