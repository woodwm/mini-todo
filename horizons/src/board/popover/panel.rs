use super::*;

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
// its place and size are chosen.
impl Panel {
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
