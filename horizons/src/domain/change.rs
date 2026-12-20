use super::{Column, Placement, Project, Schedule, Step};
use chrono::NaiveDate;

#[derive(Clone, Debug)]
pub struct Email {
    pub title: String,
    pub notes: String,
}

#[derive(Clone)]
pub enum Change {
    Batch(Vec<Change>),
    /// Period, previous text, replacement text. Empty text removes a note.
    PeriodNote(Placement, String, String),
    Priority(i64, bool),
    Order(Vec<i64>),
    Email(Email, Placement, Schedule, Option<(i64, Option<i64>)>),
    Create {
        title: String,
        place: Placement,
        parent: Option<i64>,
        schedule: Schedule,
        project: Option<(i64, Option<i64>)>,
    },
    Complete(i64, bool),
    RestoreCompletion(i64, Option<NaiveDate>),
    Details(i64, String, String, String),
    Edit(i64, String, Placement, Schedule),
    RemoveCreated(i64),
    Delete(i64),
    Restore(i64, Vec<i64>),
    Link(i64, Option<i64>),
    Assign(i64, Option<(i64, Option<i64>)>),
    Layout(i64, Vec<Column>, Vec<(i64, i64)>),
    Deadline(i64, Option<NaiveDate>),
    Project(i64, Option<String>),
    Start(Project, Vec<Step>, NaiveDate),
    UndoStart(i64, Vec<i64>),
    Organise(i64, bool, bool),
    UndoOccurrence(i64, i64),
}
