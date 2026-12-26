use super::filters::{Filters, excluded};
use super::*;

impl Board {
    pub(in crate::board) fn item_details(&self, item: &Item) -> String {
        let mut labels = vec![planning::item_when(item, today_date())];
        if item.schedule.extra_days == 0 && item.schedule != Schedule::default() {
            labels.push(hours::summary(item.schedule));
        }
        if let Some(id) = item.project
            && !self.project_name(id).is_empty()
        {
            labels.push(self.project_name(id).to_string());
        }
        if let Some(day) = item.deadline {
            labels.push(day.format("Due %-d %b %Y").to_string());
        }
        labels.join(" · ")
    }

    fn search_matches(&self, raw: &str, child: Option<i64>) -> (Vec<&Item>, usize) {
        let filter = Filters::parse(raw);
        let today = today_date();
        let banned = child
            .map(|id| excluded(self.planner.items(), id))
            .unwrap_or_default();
        let mut results: Vec<_> = self
            .planner
            .items()
            .iter()
            .filter(|item| {
                !banned.contains(&item.id)
                    && filter.accepts(item, today, || {
                        item.project.map(|id| self.project_name(id)).unwrap_or("")
                    })
            })
            .collect();
        results.sort_by_key(|i| i.done);
        let count = results.len();
        results.truncate(100);
        (results, count)
    }

    fn activate_result(&mut self, child: Option<i64>, id: i64, cx: &mut Context<Self>) {
        if let Some(child) = child {
            self.write(Change::Link(child, Some(id)), cx)
        } else {
            self.open(Panel::Inspect(id, None), self.position, cx)
        }
    }

    fn search_keys(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Panel::Search(child, query)) = self.editors.panel() else {
            return;
        };
        let key = event.keystroke.key.as_str();
        if event.keystroke.modifiers.modified() || !matches!(key, "up" | "down" | "enter") {
            return;
        }
        let child = *child;
        let (results, _) = self.search_matches(query.read(cx).value().trim(), child);
        if results.is_empty() {
            return;
        }
        let index = results
            .iter()
            .position(|item| Some(item.id) == self.editors.search_selected);
        if key == "enter" {
            // Only activate an explicitly selected, still eligible match, especially for linking.
            let Some(index) = index else { return };
            let id = results[index].id;
            self.activate_result(child, id, cx);
        } else {
            let last = results.len() - 1;
            let next = if key == "down" {
                index.map_or(0, |i| (i + 1).min(last))
            } else {
                index.map_or(last, |i| i.saturating_sub(1))
            };
            self.editors.search_selected = Some(results[next].id);
            self.editors.search_scroll.scroll_to_item(next);
            cx.notify();
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    pub(super) fn search_list(
        &self,
        query: &Entity<InputState>,
        child: Option<i64>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let raw = query.read(cx).value().trim().to_owned();
        let (results, count) = self.search_matches(&raw, child);
        // Resolve only displayed parent labels. Avoid an index or another
        // pass for flat results, and stop as soon as all parents are found.
        let mut parents: std::collections::HashMap<_, _> = results
            .iter()
            .filter_map(|item| item.parent.map(|id| (id, None)))
            .collect();
        let mut missing = parents.len();
        for item in self.planner.items() {
            if missing == 0 {
                break;
            }
            if let Some(slot) = parents.get_mut(&item.id) {
                *slot = Some(item.title.as_str());
                missing -= 1;
            }
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if child.is_some() {
                        "Choose parent"
                    } else {
                        "Search all tasks"
                    }),
            )
            .child(
                ui::named_field(query, "Search tasks", false, p)
                    .capture_key_down(cx.listener(Self::search_keys)),
            )
            .when(child.is_none(), |s| {
                s.child(self.filter_controls(&raw, query, p, cx))
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .gap_1()
                    .text_detail()
                    .text_color(p.muted)
                    .child(ui::readable(
                        div(),
                        "search-count",
                        if count > 100 {
                            format!("Showing 100 of {count} · refine your search")
                        } else if count == 0 {
                            "No matching tasks. Try a shorter search or remove a filter.".into()
                        } else if count == 1 {
                            "1 match".into()
                        } else {
                            format!("{count} matches")
                        },
                    ))
                    .when(count > 0, |s| {
                        s.child(if child.is_some() {
                            "↑ ↓ Select   ↵ Link"
                        } else {
                            "↑ ↓ Select   ↵ Open"
                        })
                    }),
            )
            .child(
                div()
                    .id("matches")
                    .track_scroll(&self.editors.search_scroll)
                    .max_h(px(250.))
                    .overflow_y_scroll()
                    .children(results.into_iter().map(|item| {
                        let id = item.id;
                        let mut when = self.item_details(item);
                        if let Some(parent) = item
                            .parent
                            .and_then(|id| parents.get(&id).copied().flatten())
                        {
                            when.push_str(" · Under ");
                            when.push_str(parent);
                        }
                        if !item.tags.is_empty() {
                            when.push_str(" · ");
                            when.push_str(&details::display_tags(&item.tags));
                        }
                        let selected = self.editors.search_selected == Some(id);
                        div()
                            .id(("result", id as u64))
                            .role(Role::Button)
                            .aria_label(format!("{} · {when}", item.title))
                            .aria_selected(selected)
                            .when(selected, |s| {
                                s.debug_selector(|| "search-selected".into())
                                    .bg(p.today)
                                    .border_color(p.accent)
                            })
                            .border_1()
                            .when(!selected, |s| {
                                s.border_color(transparent_black())
                                    .hover(move |s| s.bg(p.wash))
                            })
                            .cursor_pointer()
                            .rounded_md()
                            .p_2()
                            .child(ui::task_title(item, p))
                            .child(div().text_color(p.muted).text_detail().child(when))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.activate_result(child, id, cx)
                            }))
                    })),
            )
    }

    fn filter_controls(
        &self,
        raw: &str,
        query: &Entity<InputState>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let saved = self.saved_searches.iter().any(|s| s == raw);
        let current = raw.to_owned();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_detail()
            .child(
                ui::segments(p).flex_wrap().children(
                    [
                        ("Open", "Open tasks", "is:open"),
                        ("Done", "Done tasks", "is:done"),
                        ("★", "Starred tasks", "is:starred"),
                        ("Today", "Planned today", "when:today"),
                        ("Overdue", "Overdue tasks", "when:overdue"),
                        ("Upcoming", "Upcoming tasks", "when:upcoming"),
                    ]
                    .into_iter()
                    .map(|(label, name, token)| {
                        let query = query.clone();
                        let active = raw
                            .split_whitespace()
                            .any(|v| v.eq_ignore_ascii_case(token));
                        ui::keyboard_control(ui::segment(token, label, active, p), p)
                            .role(Role::CheckBox)
                            .aria_label(name)
                            .aria_toggled(if active {
                                Toggled::True
                            } else {
                                Toggled::False
                            })
                            .flex_none()
                            .px_2()
                            .on_click(cx.listener(move |_, _, w, cx| {
                                query.update(cx, |f, cx| {
                                    let value = f.value();
                                    let mut parts: Vec<_> = value
                                        .split_whitespace()
                                        .filter(|word| {
                                            let term = word.to_lowercase();
                                            !(term == token
                                                || (token.starts_with("when:")
                                                    && term.starts_with("when:"))
                                                || (matches!(token, "is:open" | "is:done")
                                                    && matches!(
                                                        term.as_str(),
                                                        "is:open" | "is:done"
                                                    )))
                                        })
                                        .collect();
                                    if !active {
                                        parts.push(token);
                                    }
                                    f.set_value(parts.join(" "), w, cx);
                                    f.focus(w, cx)
                                });
                                cx.notify();
                            }))
                    }),
                ),
            )
            .child(
                div()
                    .text_color(p.muted)
                    .child("Try #work, board:design or when:2027-01-15"),
            )
            .when(!raw.is_empty(), |s| {
                s.child(
                    self.action(
                        if saved {
                            "Remove saved search"
                        } else {
                            "Save search"
                        },
                        p,
                        cx,
                        move |b, _, cx| {
                            let mut list = b.saved_searches.clone();
                            if saved {
                                list.retain(|s| s != &current)
                            } else {
                                list.insert(0, current.clone())
                            }
                            let saved =
                                b.db.set("saved_searches", &serde_json::to_string(&list).unwrap());
                            match b.noted(crate::report::Operation::Preference, saved) {
                                Ok(()) => b.saved_searches = list,
                                Err(e) => b.error = Some(e.to_string()),
                            }
                            cx.notify()
                        },
                    )
                    .text_color(p.accent),
                )
            })
            .when(raw.is_empty(), |s| {
                let mut tags = std::collections::BTreeMap::new();
                for tag in self
                    .planner
                    .items()
                    .iter()
                    .flat_map(|item| item.tags.split(','))
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                {
                    tags.entry(tag.to_lowercase()).or_insert(tag);
                }
                s.when(!tags.is_empty(), |s| {
                    s.child(div().text_color(p.muted).child("Tags")).child(
                        div()
                            .id("search-tags")
                            .max_h(px(76.))
                            .overflow_y_scroll()
                            .child(div().flex().flex_wrap().gap_1().children(
                                tags.values().enumerate().map(|(idx, name)| {
                                    let tag = format!("#{name}");
                                    let query = query.clone();
                                    div()
                                        .id(("tag", idx))
                                        .role(Role::Button)
                                        .aria_label(format!("Search tag {tag}"))
                                        .map(|s| ui::keyboard_control(s, p))
                                        .cursor_pointer()
                                        .rounded_md()
                                        .px_2()
                                        .py_1()
                                        .bg(p.wash)
                                        .hover(move |s| s.bg(p.line))
                                        .child(tag.clone())
                                        .on_click(cx.listener(move |_, _, w, cx| {
                                            query.update(cx, |f, cx| {
                                                f.set_value(tag.clone(), w, cx);
                                                f.focus(w, cx)
                                            });
                                            cx.notify()
                                        }))
                                }),
                            )),
                    )
                })
            })
            .when(raw.is_empty() && !self.saved_searches.is_empty(), |s| {
                s.child(div().text_color(p.muted).child("Saved searches"))
                    .child(
                        div()
                            .id("saved-searches")
                            .max_h(px(90.))
                            .overflow_y_scroll()
                            .children(self.saved_searches.iter().enumerate().map(|(idx, name)| {
                                let query = query.clone();
                                let name = name.clone();
                                div()
                                    .id(("saved-search", idx))
                                    .role(Role::Button)
                                    .aria_label(format!("Saved search {name}"))
                                    .map(|s| ui::keyboard_control(s, p))
                                    .cursor_pointer()
                                    .rounded_md()
                                    .p_1()
                                    .hover(move |s| s.bg(p.wash))
                                    .truncate()
                                    .child(name.clone())
                                    .on_click(cx.listener(move |_, _, w, cx| {
                                        query.update(cx, |f, cx| {
                                            f.set_value(name.clone(), w, cx);
                                            f.focus(w, cx)
                                        });
                                        cx.notify()
                                    }))
                            })),
                    )
            })
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
mod dialog_keyboard {
    use super::*;

    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }

    fn press(cx: &mut VisualTestContext, key: &'static str) {
        cx.simulate_keystrokes(key);
        cx.update(|w, cx| {
            w.dispatch_event(
                PlatformInput::KeyUp(KeyUpEvent {
                    keystroke: Keystroke::parse(key).unwrap(),
                }),
                cx,
            );
        });
        draw(cx);
    }

    #[::core::prelude::v1::test]
    fn search_keeps_query_focus_and_requires_selection_to_link() {
        let root = tempfile::tempdir().unwrap();
        let db = Workspace::open(root.path(), true, today_date()).unwrap();
        let items = db.load().unwrap();
        let child = items
            .iter()
            .find(|i| i.parent.is_none() && i.progress.1 == 0)
            .unwrap()
            .id;
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (board, cx) =
            app.add_window_view(|w, cx| Board::new(db.clone(), items, vec![], true, w, cx));
        cx.simulate_resize(size(px(560.), px(680.)));
        cx.update(|w, cx| board.update(cx, |b, cx| b.start_search(w, cx)));
        draw(cx);
        press(cx, "up");
        draw(cx);
        let query = cx.update(|w, cx| {
            let b = board.read(cx);
            let Some(Panel::Search(_, query)) = b.editors.panel() else {
                panic!()
            };
            assert!(query.focus_handle(cx).is_focused(w));
            assert_eq!(
                b.editors.search_selected,
                Some(b.search_matches("", None).0.last().unwrap().id)
            );
            assert!(b.editors.search_scroll.offset().y < px(0.));
            query.clone()
        });
        cx.simulate_input("Run");
        draw(cx);
        assert!(cx.debug_bounds("search-selected").is_none());
        cx.update(|_, cx| assert_eq!(query.read(cx).value().as_ref(), "Run"));
        press(cx, "down");
        let result = cx.update(|_, cx| board.read(cx).editors.search_selected.unwrap());
        press(cx, "enter");
        cx.update(|w, cx| {
            board.update(cx, |b, cx| {
                assert!(matches!(b.editors.panel(),Some(Panel::Inspect(id,_)) if *id==result));
                b.search(Some(child), point(px(60.), px(90.)), w, cx);
            })
        });
        draw(cx);
        press(cx, "enter");
        cx.update(|_, cx| {
            let b = board.read(cx);
            assert!(matches!(b.editors.panel(), Some(Panel::Search(Some(_), _))));
            assert!(b.item(child).parent.is_none());
        });
        press(cx, "down");
        let parent = cx.update(|_, cx| board.read(cx).editors.search_selected.unwrap());
        assert_ne!(parent, child);
        press(cx, "enter");
        assert_eq!(
            db.load()
                .unwrap()
                .iter()
                .find(|i| i.id == child)
                .unwrap()
                .parent,
            Some(parent)
        );
    }

    #[::core::prelude::v1::test]
    fn enter_on_a_search_filter_tag_or_saved_search_runs_only_that_control() {
        let root = tempfile::tempdir().unwrap();
        let db = Workspace::open(root.path(), true, today_date()).unwrap();
        db.set("saved_searches", r#"["is:starred"]"#).unwrap();
        let mut items = db.load().unwrap();
        items[0].tags = "work".into();
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (board, cx) =
            app.add_window_view(|w, cx| Board::new(db.clone(), items, vec![], true, w, cx));
        cx.simulate_accessibility_activation();
        draw(cx);
        let label = |cx: &mut VisualTestContext| {
            let json = cx.update(|w, _| w.debug_a11y_tree_json().unwrap());
            let tree: serde_json::Value = serde_json::from_str(&json).unwrap();
            let id = tree["gpui_focus"].as_str().unwrap_or("");
            tree["nodes"][id]["aria"]["label"]
                .as_str()
                .unwrap_or("")
                .to_owned()
        };
        for (control, value) in [
            ("Done tasks", "is:done"),
            ("Search tag #work", "#work"),
            ("Saved search is:starred", "is:starred"),
        ] {
            cx.update(|w, cx| {
                board.update(cx, |b, cx| b.search(None, point(px(60.), px(90.)), w, cx))
            });
            draw(cx);
            press(cx, "down");
            cx.update(|_, cx| assert!(board.read(cx).editors.search_selected.is_some()));
            for _ in 0..30 {
                if label(cx) == control {
                    break;
                }
                press(cx, "tab");
            }
            assert_eq!(label(cx), control);
            press(cx, "enter");
            cx.update(|_, cx| {
                // Still searching, with the control run once: a second run would
                // have turned the filter off again.
                let Some(Panel::Search(_, query)) = board.read(cx).editors.panel() else {
                    panic!("Enter on {control} opened a result");
                };
                assert_eq!(query.read(cx).value().as_ref(), value);
            });
            cx.update(|w, cx| board.update(cx, |b, cx| b.cancel_plan(w, cx)));
            draw(cx);
        }
    }

    #[::core::prelude::v1::test]
    fn confirmations_start_on_cancel_and_restore_the_preceding_input() {
        let root = tempfile::tempdir().unwrap();
        let db = Workspace::open(root.path(), true, today_date()).unwrap();
        let items = db.load().unwrap();
        let id = items[0].id;
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (board, cx) =
            app.add_window_view(|w, cx| Board::new(db.clone(), items, vec![], true, w, cx));
        cx.update(|w, cx| board.update(cx, |b, cx| b.open_inbox(w, cx)));
        draw(cx);
        for cancel in ["enter", "escape"] {
            cx.update(|_, cx| {
                board.update(cx, |b, cx| {
                    b.open(Panel::ConfirmDelete(id), point(px(80.), px(80.)), cx)
                })
            });
            draw(cx);
            cx.update(|w, cx| {
                assert!(
                    board
                        .read(cx)
                        .editors
                        .confirmation
                        .as_ref()
                        .unwrap()
                        .cancel
                        .is_focused(w)
                )
            });
            if cancel == "escape" {
                for key in ["tab", "tab", "shift-tab"] {
                    press(cx, key);
                }
                cx.update(|w, cx| {
                    assert!(
                        board
                            .read(cx)
                            .editors
                            .confirmation
                            .as_ref()
                            .unwrap()
                            .submit
                            .is_focused(w)
                    )
                });
            }
            press(cx, cancel);
            cx.update(|w, cx| {
                let b = board.read(cx);
                assert!(b.editors.panel().is_none());
                assert!(b.capture.focus_handle(cx).is_focused(w));
            });
            assert!(db.load().unwrap().iter().any(|item| item.id == id));
        }
    }
}
