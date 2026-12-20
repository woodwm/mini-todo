use super::agenda;
use crate::domain::Item;
use chrono::NaiveDate;
use std::collections::{HashMap, HashSet};

pub fn excluded(items: &[Item], root: i64) -> HashSet<i64> {
    let mut children: HashMap<i64, Vec<i64>> = HashMap::new();
    for item in items {
        if let Some(parent) = item.parent {
            children.entry(parent).or_default().push(item.id);
        }
    }
    let mut stack = vec![root];
    let mut seen = HashSet::new();
    while let Some(id) = stack.pop() {
        if seen.insert(id) {
            stack.extend(children.remove(&id).unwrap_or_default())
        }
    }
    seen
}

// Each term may match a different field. A leading # requires a whole tag.
fn matches_search(title: &str, notes: &str, tags: &str, query_lower: &str) -> bool {
    if query_lower.is_empty() {
        return true;
    }
    let title = title.to_lowercase();
    let notes = notes.to_lowercase();
    let tags = tags.to_lowercase();
    let tag_char = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-');
    if let Some(tag) = query_lower.strip_prefix('#')
        && tags
            .split(',')
            .any(|s| s.trim().trim_start_matches('#') == tag)
    {
        return true;
    }
    query_lower.split_whitespace().all(|term| {
        if let Some(tag) = term.strip_prefix('#').filter(|t| !t.is_empty()) {
            tags.split(',')
                .any(|s| s.trim().trim_start_matches('#') == tag)
                || [&title, &notes].iter().any(|field| {
                    field.match_indices(term).any(|(start, _)| {
                        !field[..start].ends_with(tag_char)
                            && !field[start + term.len()..].starts_with(tag_char)
                    })
                })
        } else {
            title.contains(term) || notes.contains(term) || tags.contains(term)
        }
    })
}

#[derive(Default)]
pub struct Filters {
    text: String,
    done: Option<bool>,
    starred: bool,
    date: String,
    boards: Vec<String>,
}
impl Filters {
    pub fn parse(raw: &str) -> Self {
        let mut filters = Self::default();
        let lower = raw.to_lowercase();
        let mut words = Vec::new();
        for term in lower.split_whitespace() {
            match term {
                "is:open" => filters.done = Some(false),
                "is:done" => filters.done = Some(true),
                "is:starred" => filters.starred = true,
                _ if term.starts_with("board:") && term.len() > 6 => {
                    filters.boards.push(term[6..].into())
                }
                _ if term.starts_with("when:") && term.len() > 5 => filters.date = term[5..].into(),
                _ => words.push(term),
            }
        }
        filters.text = words.join(" ");
        filters
    }
    pub fn accepts<'a>(&self, i: &Item, today: NaiveDate, board: impl FnOnce() -> &'a str) -> bool {
        self.accepts_with_notes(i, today, board, true)
    }

    pub(super) fn accepts_with_notes<'a>(
        &self,
        i: &Item,
        today: NaiveDate,
        board: impl FnOnce() -> &'a str,
        include_notes: bool,
    ) -> bool {
        if self.done.is_some_and(|done| done != i.done) || (self.starred && !i.priority) {
            return false;
        }
        if !self.boards.is_empty() {
            let name = board().to_lowercase();
            if !self.boards.iter().all(|s| name.contains(s)) {
                return false;
            }
        }
        let next = agenda::next_date(i);
        let date_ok = match self.date.as_str() {
            "" => true,
            "overdue" => i.overdue(today),
            "upcoming" => next.is_some_and(|d| d > today),
            "today" => agenda::counts_today(i, today),
            date => date
                .parse::<NaiveDate>()
                .is_ok_and(|d| i.deadline == Some(d) || i.scheduled_on(d)),
        };
        let notes = if include_notes { i.notes.as_str() } else { "" };
        date_ok && matches_search(&i.title, notes, &i.tags, &self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Horizon;
    use chrono::Duration;

    fn task(id: i64, parent: Option<i64>) -> Item {
        Item {
            id,
            parent,
            title: "Review".into(),
            notes: "Follow up".into(),
            tags: "work".into(),
            priority: true,
            lane: Horizon::Today,
            done: false,
            completed_on: None,
            period: None,
            progress: (0, 0),
            schedule: Default::default(),
            project: None,
            column: None,
            deadline: None,
        }
    }

    #[test]
    fn parent_search_excludes_the_task_and_its_descendants() {
        let tasks = [
            task(1, None),
            task(2, Some(1)),
            task(3, Some(2)),
            task(4, Some(3)),
            task(5, Some(1)),
        ];
        assert_eq!(excluded(&tasks, 2), HashSet::from([2, 3, 4]));
    }

    #[test]
    fn search_combines_fields_and_matches_whole_tags() {
        let found = |q| {
            matches_search(
                "Report #Team-A",
                "Review (#项目) #Workshop",
                "Work, Travel",
                q,
            )
        };
        assert!(found("report review #work #项目"));
        assert!(found("  #team-a  travel "));
        assert!(found(""));
        assert!(!found("#team"));
        assert!(!found("#wor"));
        assert!(!found("report missing #work"));
        assert!(!matches_search(
            "report",
            "x#work #work_item #workshop",
            "",
            "#work"
        ));
    }

    #[test]
    fn active_ranges_are_searchable_until_their_last_day() {
        let today: NaiveDate = "2028-02-29".parse().unwrap();
        let mut i = task(1, None);
        i.period = today.pred_opt();
        i.schedule.extra_days = 2;
        let matches = |q: &str, d| Filters::parse(q).accepts(&i, d, || "");
        assert!(matches("when:2028-02-29", today));
        assert!(matches("when:2028-03-01", today));
        assert!(!matches("when:2028-03-02", today));
        assert!(matches("when:today", today));
        assert!(!matches("when:upcoming", today));
        assert!(!matches("when:overdue", today + Duration::days(1)));
        assert!(matches("when:overdue", today + Duration::days(2)));
    }

    #[test]
    fn combined_filters_use_the_earlier_date_and_whole_tags() {
        let day: NaiveDate = "2027-01-15".parse().unwrap();
        let mut item = task(1, None);
        item.period = Some(day + Duration::days(1));
        item.deadline = Some(day - Duration::days(1));
        let found = |q: &str| Filters::parse(q).accepts(&item, day, || "Design sprint");
        assert!(found(
            "is:open is:starred when:overdue board:design #work follow"
        ));
        assert!(found("when:2027-01-16"));
        for q in ["is:done", "when:upcoming", "board:finance", "#wor"] {
            assert!(!found(q));
        }
    }
}
