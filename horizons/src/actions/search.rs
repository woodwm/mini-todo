use super::filters::{Filters, excluded};
use super::*;

impl Board {
    pub(in crate::board) fn item_details(&self, item: &Item) -> String {
        let mut labels = vec![planning::when_label(item.lane, item.period, today_date())];
        if item.schedule != Schedule::default() {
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

    pub(super) fn search_list(
        &self,
        query: &Entity<InputState>,
        child: Option<i64>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let raw = query.read(cx).value().trim().to_owned();
        let filter = Filters::parse(&raw);
        let today = today_date();
        let banned = child
            .map(|id| excluded(&self.items, id))
            .unwrap_or_default();
        let mut results: Vec<_> = self
            .items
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
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(if child.is_some() {
                "Choose parent"
            } else {
                "Search all tasks"
            })
            .child(Input::new(query))
            .when(child.is_none(), |s| {
                s.child(self.filter_controls(&raw, query, p, cx))
            })
            .child(div().text_xs().text_color(p.muted).child(if count > 100 {
                format!("Showing 100 of {count} · refine your search")
            } else if count == 0 {
                "No matching tasks. Try a shorter search or remove a filter.".into()
            } else if count == 1 {
                "1 match".into()
            } else {
                format!("{count} matches")
            }))
            .child(
                div()
                    .id("matches")
                    .max_h(px(250.))
                    .overflow_y_scroll()
                    .children(results.into_iter().take(100).map(|item| {
                        let id = item.id;
                        let mut when = self.item_details(item);
                        if item.priority {
                            when.insert_str(0, "★ ");
                        }
                        if let Some(parent) = item
                            .parent
                            .and_then(|id| self.items.iter().find(|i| i.id == id))
                        {
                            when.push_str(" · Under ");
                            when.push_str(&parent.title);
                        }
                        if !item.tags.is_empty() {
                            when.push_str(" · ");
                            when.push_str(&details::display_tags(&item.tags));
                        }
                        div()
                            .id(("result", id as u64))
                            .cursor_pointer()
                            .rounded_md()
                            .p_2()
                            .hover(move |s| s.bg(p.wash))
                            .child(
                                div()
                                    .when(item.done, |s| s.line_through().text_color(p.muted))
                                    .child(item.title.clone()),
                            )
                            .child(div().text_color(p.muted).text_xs().child(when))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(child) = child {
                                    this.write(Change::Link(child, Some(id)), cx)
                                } else {
                                    this.open(Panel::Inspect(id, None), this.position, cx)
                                }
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
            .gap_1()
            .text_xs()
            .child(
                div().flex().flex_wrap().gap_1().children(
                    [
                        ("Open", "is:open"),
                        ("Done", "is:done"),
                        ("★", "is:starred"),
                        ("Today", "when:today"),
                        ("Overdue", "when:overdue"),
                        ("Upcoming", "when:upcoming"),
                    ]
                    .into_iter()
                    .map(|(label, token)| {
                        let query = query.clone();
                        let active = raw
                            .split_whitespace()
                            .any(|v| v.eq_ignore_ascii_case(token));
                        div()
                            .id(token)
                            .cursor_pointer()
                            .rounded_md()
                            .px_2()
                            .py_1()
                            .child(label)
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
                            .bg(if active { p.accent } else { p.wash })
                            .text_color(if active { p.paper } else { p.ink })
                            .hover(move |s| s.text_color(p.accent).bg(p.line))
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
                            match store::recovery::set(
                                &b.db,
                                "saved_searches",
                                &serde_json::to_string(&list).unwrap(),
                            ) {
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
                    .items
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
