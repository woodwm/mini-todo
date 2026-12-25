//! What a screen reader hears without moving: errors, and where a task went.
//! Nothing here is drawn.

use super::*;
use gpui_kit::accesskit;

#[cfg(all(test, target_os = "macos", feature = "preview"))]
mod tests;

#[derive(Default)]
pub(super) struct Announcer {
    text: SharedString,
    /// Changes with every announcement, so that the same words are said again.
    count: usize,
    /// The error already announced.
    pub error: Option<String>,
    /// The task or column being moved, until its change is sent to be saved.
    pub moving: Option<i64>,
}

/// What to say once a change has been saved.
pub(super) enum Outcome {
    Said(String),
    /// A task's place in its group, which is known only after the save.
    Placed(i64),
    /// A task that changed column or board.
    Assigned(i64),
    Column(i64, i64),
}

impl Board {
    pub(super) fn announce(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.announcer.text = text.into();
        self.announcer.count += 1;
        cx.notify()
    }

    /// Announce an error that has appeared since the last frame.
    pub(super) fn announce_error(&mut self, cx: &mut Context<Self>) {
        let error = self.error.clone().or_else(|| self.sync.form_error());
        if error != self.announcer.error {
            if let Some(error) = &error {
                self.announce(error.clone(), cx);
            }
            self.announcer.error = error;
        }
    }

    /// The one polite live region. It is in every frame of the main window.
    pub(super) fn live_region(&self) -> impl IntoElement {
        let text = self.announcer.text.clone();
        Live(
            div()
                .id(("announcement", self.announcer.count))
                .role(Role::Status)
                .when(!text.is_empty(), |s| {
                    s.aria_label(text.clone()).aria_value(text)
                })
                .absolute()
                .top_0()
                .left_0()
                .size(px(1.)),
        )
    }

    /// What `command` will have done, read before it is saved.
    pub(super) fn outcome(&mut self, command: &PreparedCommand) -> Option<Outcome> {
        if command.is_undo() {
            return None;
        }
        let moving = self.announcer.moving.take();
        let title = |id: i64| self.items.iter().find(|i| i.id == id).map(|i| &i.title);
        Some(match command.change() {
            Change::Complete(id, done) => {
                let verb = if *done { "Completed" } else { "Reopened" };
                Outcome::Said(format!("{verb} {}", title(*id)?))
            }
            Change::Delete(id) => Outcome::Said(format!("Deleted {}", title(*id)?)),
            Change::Order(ids) => Outcome::Placed(moving.filter(|id| ids.contains(id))?),
            Change::Assign(id, _) => Outcome::Assigned(*id),
            Change::Layout(board, columns, _) => {
                let col = moving?;
                let before = &self.projects.iter().find(|p| p.id == *board)?.columns;
                let was = before.iter().position(|c| c.id == col)?;
                if columns.iter().position(|c| c.id == col)? == was {
                    return None;
                }
                Outcome::Column(*board, col)
            }
            Change::Batch(changes) => match changes.as_slice() {
                // A card dropped into another column.
                [Change::Assign(id, _), Change::Order(_)] => Outcome::Assigned(*id),
                all if all.iter().all(|c| matches!(c, Change::Complete(_, true))) => {
                    Outcome::Said(format!("Completed {}", tasks(all.len())))
                }
                all if all.iter().all(|c| matches!(c, Change::Delete(_))) => {
                    Outcome::Said(format!("Deleted {}", tasks(all.len())))
                }
                _ => return None,
            },
            _ => return None,
        })
    }

    pub(super) fn announce_outcome(&mut self, outcome: Outcome, cx: &mut Context<Self>) {
        let text = match outcome {
            Outcome::Said(text) => Some(text),
            Outcome::Placed(id) => self
                .place_in_group(id)
                .map(|(at, of)| format!("Moved to {at} of {of}")),
            Outcome::Assigned(id) => self.items.iter().find(|i| i.id == id).and_then(|item| {
                let board = self.projects.iter().find(|p| Some(p.id) == item.project)?;
                let column = board.columns.iter().find(|c| Some(c.id) == item.column);
                Some(match (column, self.place_in_group(id)) {
                    (Some(column), Some((at, of))) => {
                        format!("Moved to {}, {at} of {of}", column.name)
                    }
                    _ => format!("Moved to {}", board.name),
                })
            }),
            Outcome::Column(board, col) => {
                self.projects.iter().find(|p| p.id == board).and_then(|p| {
                    let at = p.columns.iter().position(|c| c.id == col)?;
                    Some(format!("Moved to {} of {}", at + 1, p.columns.len()))
                })
            }
        };
        if let Some(text) = text {
            self.announce(text, cx);
        }
    }

    /// Where a task stands among those it is ordered with, as the page lists them.
    pub(super) fn place_in_group(&self, id: i64) -> Option<(usize, usize)> {
        let task = self.items.iter().find(|i| i.id == id)?;
        // A board's cards include the completed ones; its List orders only the open ones.
        let cards = matches!(self.page, Page::Project(b) if !self.lists.contains(&b));
        let mut group: Vec<_> = self
            .items
            .iter()
            .filter(|i| {
                if cards {
                    i.project == task.project && i.column == task.column
                } else {
                    self.reorder_group(i, task)
                }
            })
            .map(|i| i.id)
            .collect();
        // Backlog lists the newest first.
        if self.page == Page::Inbox {
            group.reverse();
        }
        let at = group.iter().position(|&i| i == id)?;
        Some((at + 1, group.len()))
    }
}

fn tasks(count: usize) -> String {
    let noun = if count == 1 { "task" } else { "tasks" };
    format!("{count} {noun}")
}

/// Marks an element's accessibility node as a polite live region, which GPUI
/// has no setter for.
struct Live<E>(E);

impl<E: Element> Element for Live<E> {
    type RequestLayoutState = E::RequestLayoutState;
    type PrepaintState = E::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        self.0.id()
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        self.0.source_location()
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.0.request_layout(id, inspector, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.0.prepaint(id, inspector, bounds, layout, window, cx)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.0
            .paint(id, inspector, bounds, layout, prepaint, window, cx)
    }

    fn a11y_role(&self) -> Option<Role> {
        self.0.a11y_role()
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        self.0.write_a11y_info(node);
        node.set_live(accesskit::Live::Polite);
    }

    fn a11y_synthetic_children(
        &mut self,
        prepaint: &mut Self::PrepaintState,
        builder: &mut A11ySubtreeBuilder,
    ) {
        self.0.a11y_synthetic_children(prepaint, builder);
    }
}
