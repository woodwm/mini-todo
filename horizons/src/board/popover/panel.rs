//! Every popover, and the rules that depend on which one is open. What a popover
//! contains is in `content.rs`.
use super::*;

/// The popover that is open, with what it is about.
pub(in crate::board) enum Panel {
    UndoHistory(usize),
    BatchSchedule,
    BatchTag(Entity<InputState>),
    BatchDelete,
    RestoreBackup(std::path::PathBuf),
    When(i64, editor::Plan),
    Browse(Horizon),
    DatePicker,
    GoToDate,
    Menu(i64),
    BoardMenu(i64),
    MoveCard(i64, i64),
    ColumnMenu(i64, i64),
    Field(Field, Entity<InputState>),
    RemoveColumn(i64, i64),
    Search(Option<i64>, Entity<InputState>),
    Boards(Option<i64>),
    NewBoard(Entity<InputState>, templates::Draft),
    ConfirmDelete(i64),
    ConfirmBoard(i64),
    ConfirmMove(i64, Placement),
    Pages,
    Earlier(Horizon),
    Choose(backlog::Choose),
    List(Placement),
    Inspect(i64, Option<Box<details::Editor>>),
    InspectMenu(i64, FocusHandle),
    Task(TaskEditor),
}

/// What popovers of a sort have in common.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::board) enum PanelKind {
    /// Docked task details.
    Details,
    /// A list of commands, where Up and Down also move between them.
    Menu,
    /// A question with two buttons, which holds focus on them.
    Confirmation,
    /// A form with a typed date, whose keys `schedule_keys` handles.
    DateForm,
    /// Lists, pickers and other forms.
    Other,
}

/// Where a popover hangs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Anchoring {
    /// From a lane's header, which renders it.
    LaneHeader,
    /// From the date in a page's header, which renders it.
    DateButton,
    /// From the left edge of a toolbar button, which renders it.
    ToolbarButton,
    /// From the right edge of the toolbar's search button, which renders it.
    SearchButton,
    /// Under the right end of the toolbar.
    ToolbarCorner,
    /// In the middle of the workspace.
    Center,
    /// From the control that opened it, or else beside the point that did.
    Opener,
    /// Docked to the right edge of the window.
    Details,
}

// The matches here have no wildcard arm, so a new panel does not compile until
// its rules are chosen.
impl Panel {
    pub(in crate::board) fn kind(&self) -> PanelKind {
        match self {
            Self::Inspect(..) => PanelKind::Details,
            Self::Menu(_) | Self::BoardMenu(_) | Self::ColumnMenu(..) | Self::InspectMenu(..) => {
                PanelKind::Menu
            }
            Self::BatchDelete
            | Self::RestoreBackup(_)
            | Self::RemoveColumn(..)
            | Self::ConfirmDelete(_)
            | Self::ConfirmBoard(_)
            | Self::ConfirmMove(..) => PanelKind::Confirmation,
            Self::When(..) | Self::Task(_) | Self::Field(Field::Deadline(_), _) => {
                PanelKind::DateForm
            }
            Self::UndoHistory(_)
            | Self::BatchSchedule
            | Self::BatchTag(_)
            | Self::Browse(_)
            | Self::DatePicker
            | Self::GoToDate
            | Self::MoveCard(..)
            | Self::Field(Field::BoardName(_) | Field::ColumnName(..), _)
            | Self::Search(..)
            | Self::Boards(_)
            | Self::NewBoard(..)
            | Self::Pages
            | Self::Earlier(_)
            | Self::Choose(_)
            | Self::List(_) => PanelKind::Other,
        }
    }

    /// Whether a change from the command line must wait until the popover closes.
    pub(in crate::board) fn blocks_external_writes(&self) -> bool {
        match self {
            Self::Pages
            | Self::Earlier(_)
            | Self::Choose(_)
            | Self::List(_)
            | Self::Browse(_)
            | Self::DatePicker
            | Self::GoToDate
            | Self::Search(None, _)
            | Self::Boards(None)
            | Self::Menu(_)
            | Self::BoardMenu(_)
            | Self::ColumnMenu(..) => false,
            Self::UndoHistory(_)
            | Self::BatchSchedule
            | Self::BatchTag(_)
            | Self::BatchDelete
            | Self::RestoreBackup(_)
            | Self::When(..)
            | Self::MoveCard(..)
            | Self::Field(..)
            | Self::RemoveColumn(..)
            | Self::Search(Some(_), _)
            | Self::Boards(Some(_))
            | Self::NewBoard(..)
            | Self::ConfirmDelete(_)
            | Self::ConfirmBoard(_)
            | Self::ConfirmMove(..)
            | Self::Inspect(..)
            | Self::InspectMenu(..)
            | Self::Task(_) => true,
        }
    }

    /// The task whose open details stay docked behind the popover.
    pub(in crate::board) fn keeps_details_of(&self) -> Option<i64> {
        match *self {
            Self::When(id, _)
            | Self::Boards(Some(id))
            | Self::Field(Field::Deadline(id), _)
            | Self::InspectMenu(id, _)
            | Self::ConfirmDelete(id) => Some(id),
            Self::Task(ref task) => task.parent,
            Self::UndoHistory(_)
            | Self::BatchSchedule
            | Self::BatchTag(_)
            | Self::BatchDelete
            | Self::RestoreBackup(_)
            | Self::Browse(_)
            | Self::DatePicker
            | Self::GoToDate
            | Self::Menu(_)
            | Self::BoardMenu(_)
            | Self::MoveCard(..)
            | Self::ColumnMenu(..)
            | Self::Field(Field::BoardName(_) | Field::ColumnName(..), _)
            | Self::RemoveColumn(..)
            | Self::Search(..)
            | Self::Boards(None)
            | Self::NewBoard(..)
            | Self::ConfirmBoard(_)
            | Self::ConfirmMove(..)
            | Self::Pages
            | Self::Earlier(_)
            | Self::Choose(_)
            | Self::List(_)
            | Self::Inspect(..) => None,
        }
    }

    /// Whether the popover places focus itself when it opens over task details.
    /// With any other, the board takes focus unless the popover already has it.
    pub(in crate::board) fn places_own_focus(&self) -> bool {
        match self {
            Self::Field(..)
            | Self::When(..)
            | Self::InspectMenu(..)
            | Self::ConfirmDelete(_)
            | Self::Task(_) => true,
            Self::UndoHistory(_)
            | Self::BatchSchedule
            | Self::BatchTag(_)
            | Self::BatchDelete
            | Self::RestoreBackup(_)
            | Self::Browse(_)
            | Self::DatePicker
            | Self::GoToDate
            | Self::Menu(_)
            | Self::BoardMenu(_)
            | Self::MoveCard(..)
            | Self::ColumnMenu(..)
            | Self::RemoveColumn(..)
            | Self::Search(..)
            | Self::Boards(_)
            | Self::NewBoard(..)
            | Self::ConfirmBoard(_)
            | Self::ConfirmMove(..)
            | Self::Pages
            | Self::Earlier(_)
            | Self::Choose(_)
            | Self::List(_)
            | Self::Inspect(..) => false,
        }
    }

    /// Tells popovers of one variant apart, so that focus enters each anew.
    /// Those that give 0 count as the same popover whatever they are about.
    pub(in crate::board) fn focus_id(&self) -> i64 {
        match *self {
            Self::When(id, _)
            | Self::Menu(id)
            | Self::BoardMenu(id)
            | Self::ConfirmDelete(id)
            | Self::ConfirmBoard(id)
            | Self::ConfirmMove(id, _)
            | Self::MoveCard(_, id)
            | Self::ColumnMenu(_, id)
            | Self::RemoveColumn(_, id)
            | Self::Inspect(id, _)
            | Self::InspectMenu(id, _) => id,
            Self::UndoHistory(_)
            | Self::BatchSchedule
            | Self::BatchTag(_)
            | Self::BatchDelete
            | Self::RestoreBackup(_)
            | Self::Browse(_)
            | Self::DatePicker
            | Self::GoToDate
            | Self::Field(..)
            | Self::Search(..)
            | Self::Boards(_)
            | Self::NewBoard(..)
            | Self::Pages
            | Self::Earlier(_)
            | Self::Choose(_)
            | Self::List(_)
            | Self::Task(_) => 0,
        }
    }

    /// Whether date help can show below the popover, which then keeps clear of it.
    pub(super) fn has_date_help(&self) -> bool {
        match self {
            Self::When(..) => true,
            Self::Task(task) => task.plan.date_open(),
            Self::UndoHistory(_)
            | Self::BatchSchedule
            | Self::BatchTag(_)
            | Self::BatchDelete
            | Self::RestoreBackup(_)
            | Self::Browse(_)
            | Self::DatePicker
            | Self::GoToDate
            | Self::Menu(_)
            | Self::BoardMenu(_)
            | Self::MoveCard(..)
            | Self::ColumnMenu(..)
            | Self::Field(..)
            | Self::RemoveColumn(..)
            | Self::Search(..)
            | Self::Boards(_)
            | Self::NewBoard(..)
            | Self::ConfirmDelete(_)
            | Self::ConfirmBoard(_)
            | Self::ConfirmMove(..)
            | Self::Pages
            | Self::Earlier(_)
            | Self::Choose(_)
            | Self::List(_)
            | Self::Inspect(..)
            | Self::InspectMenu(..) => false,
        }
    }

    /// What a screen reader calls the panel.
    pub(super) fn name(&self, board: &Board) -> String {
        let task = |id: i64| board.planner.item(id).map_or("", |i| i.title.as_str());
        let column = |project: i64, id: i64| {
            board
                .planner
                .project(project)
                .and_then(|p| p.columns.iter().find(|c| c.id == id))
                .map_or("", |c| c.name.as_str())
        };
        match *self {
            Self::UndoHistory(_) => "Undo history".into(),
            Self::BatchSchedule => "Choose a day for selected tasks".into(),
            Self::BatchTag(_) => "Add tags to selected tasks".into(),
            Self::BatchDelete => format!("Move {} tasks to Trash?", board.selection.ids.len()),
            Self::RestoreBackup(_) => "Restore backup".into(),
            Self::When(id, _) => format!("Schedule “{}”", task(id)),
            Self::Browse(lane) => format!("Choose a period for {}", calendar::name(lane)),
            Self::DatePicker => "Choose a date".into(),
            Self::GoToDate => "Go to date".into(),
            Self::Menu(id) => format!("Actions for “{}”", task(id)),
            Self::BoardMenu(id) => format!("Options for board “{}”", board.project_name(id)),
            Self::MoveCard(_, id) => format!("Move “{}” to a column", task(id)),
            Self::ColumnMenu(project, id) => {
                format!("Options for column “{}”", column(project, id))
            }
            Self::Field(Field::BoardName(id), _) => {
                format!("Rename board “{}”", board.project_name(id))
            }
            Self::Field(Field::ColumnName(_, None), _) => "New column".into(),
            Self::Field(Field::ColumnName(project, Some(id)), _) => {
                format!("Rename column “{}”", column(project, id))
            }
            Self::Field(Field::Deadline(id), _) => format!("Deadline for “{}”", task(id)),
            Self::RemoveColumn(project, id) => format!("Delete column “{}”?", column(project, id)),
            Self::Search(None, _) => "Search".into(),
            Self::Search(Some(id), _) => format!("Choose a parent for “{}”", task(id)),
            Self::Boards(None) => "Project boards".into(),
            Self::Boards(Some(id)) => format!("Choose a board for “{}”", task(id)),
            Self::NewBoard(..) => "New board".into(),
            Self::ConfirmDelete(id) => format!("Delete “{}”?", task(id)),
            Self::ConfirmBoard(id) => format!("Remove board “{}”?", board.project_name(id)),
            Self::ConfirmMove(id, _) => format!("Move “{}”?", task(id)),
            Self::Pages => "Pages".into(),
            Self::Earlier(_) => "Earlier unfinished items".into(),
            Self::Choose(_) => "Choose from Backlog".into(),
            Self::List(place) => place.lane.subtitle(place.date),
            Self::Inspect(id, _) => format!("Details of “{}”", task(id)),
            Self::InspectMenu(id, _) => format!("More actions for “{}”", task(id)),
            Self::Task(ref t) => match t.parent {
                Some(id) => format!("New subtask of “{}”", task(id)),
                None => "New task".into(),
            },
        }
    }

    pub(super) fn anchoring(&self) -> Anchoring {
        match self {
            Self::Browse(_) => Anchoring::LaneHeader,
            Self::DatePicker => Anchoring::DateButton,
            Self::Pages | Self::GoToDate => Anchoring::ToolbarButton,
            Self::Search(None, _) => Anchoring::SearchButton,
            Self::UndoHistory(_)
            | Self::Task(TaskEditor {
                from_toolbar: true, ..
            }) => Anchoring::ToolbarCorner,
            Self::ConfirmMove(..) => Anchoring::Center,
            Self::Inspect(..) => Anchoring::Details,
            Self::BatchSchedule
            | Self::BatchTag(_)
            | Self::BatchDelete
            | Self::RestoreBackup(_)
            | Self::When(..)
            | Self::Menu(_)
            | Self::BoardMenu(_)
            | Self::MoveCard(..)
            | Self::ColumnMenu(..)
            | Self::Field(..)
            | Self::RemoveColumn(..)
            | Self::Search(Some(_), _)
            | Self::Boards(_)
            | Self::NewBoard(..)
            | Self::ConfirmDelete(_)
            | Self::ConfirmBoard(_)
            | Self::Earlier(_)
            | Self::Choose(_)
            | Self::List(_)
            | Self::InspectMenu(..)
            | Self::Task(TaskEditor {
                from_toolbar: false,
                ..
            }) => Anchoring::Opener,
        }
    }

    /// Whether the control that opened the popover also draws it.
    pub(in crate::board) fn renders_at_control(&self) -> bool {
        match self.anchoring() {
            Anchoring::LaneHeader
            | Anchoring::DateButton
            | Anchoring::ToolbarButton
            | Anchoring::SearchButton => true,
            Anchoring::ToolbarCorner
            | Anchoring::Center
            | Anchoring::Opener
            | Anchoring::Details => false,
        }
    }

    /// The popover's width. `details` is the width chosen for task details.
    pub(super) fn width(&self, details: f32, max: f32) -> f32 {
        let preferred = match self {
            Self::Inspect(..) => details,
            Self::InspectMenu(..) => 144.,
            // Each command menu is as wide as its own content needs.
            Self::BoardMenu(_) => 200.,
            Self::ColumnMenu(..) => 224.,
            Self::Menu(_) => 240.,
            Self::Search(..) | Self::UndoHistory(_) => 440.,
            Self::Task(_)
            | Self::When(..)
            | Self::Field(Field::Deadline(_), _)
            | Self::BatchSchedule => 380.,
            Self::Choose(_) => 340.,
            Self::BatchTag(_)
            | Self::BatchDelete
            | Self::RestoreBackup(_)
            | Self::Browse(_)
            | Self::DatePicker
            | Self::GoToDate
            | Self::MoveCard(..)
            | Self::Field(Field::BoardName(_) | Field::ColumnName(..), _)
            | Self::RemoveColumn(..)
            | Self::Boards(_)
            | Self::NewBoard(..)
            | Self::ConfirmDelete(_)
            | Self::ConfirmBoard(_)
            | Self::ConfirmMove(..)
            | Self::Pages
            | Self::Earlier(_)
            | Self::List(_) => 320.,
        };
        preferred.min(max)
    }

    /// Forms set their rows closer together than other popovers.
    pub(super) fn has_tight_rows(&self) -> bool {
        match self {
            Self::When(..) | Self::Task(_) => true,
            Self::UndoHistory(_)
            | Self::BatchSchedule
            | Self::BatchTag(_)
            | Self::BatchDelete
            | Self::RestoreBackup(_)
            | Self::Browse(_)
            | Self::DatePicker
            | Self::GoToDate
            | Self::Menu(_)
            | Self::BoardMenu(_)
            | Self::MoveCard(..)
            | Self::ColumnMenu(..)
            | Self::Field(..)
            | Self::RemoveColumn(..)
            | Self::Search(..)
            | Self::Boards(_)
            | Self::NewBoard(..)
            | Self::ConfirmDelete(_)
            | Self::ConfirmBoard(_)
            | Self::ConfirmMove(..)
            | Self::Pages
            | Self::Earlier(_)
            | Self::Choose(_)
            | Self::List(_)
            | Self::Inspect(..)
            | Self::InspectMenu(..) => false,
        }
    }

    /// Lists of commands keep a narrow margin around them.
    pub(super) fn has_narrow_margin(&self) -> bool {
        match self {
            Self::Menu(_) | Self::BoardMenu(_) | Self::ColumnMenu(..) => true,
            Self::UndoHistory(_)
            | Self::BatchSchedule
            | Self::BatchTag(_)
            | Self::BatchDelete
            | Self::RestoreBackup(_)
            | Self::Browse(_)
            | Self::DatePicker
            | Self::GoToDate
            | Self::When(..)
            | Self::Task(_)
            | Self::MoveCard(..)
            | Self::Field(..)
            | Self::RemoveColumn(..)
            | Self::Search(..)
            | Self::Boards(_)
            | Self::NewBoard(..)
            | Self::ConfirmDelete(_)
            | Self::ConfirmBoard(_)
            | Self::ConfirmMove(..)
            | Self::Pages
            | Self::Earlier(_)
            | Self::Choose(_)
            | Self::List(_)
            | Self::Inspect(..)
            | Self::InspectMenu(..) => false,
        }
    }
}
