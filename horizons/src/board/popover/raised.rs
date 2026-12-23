//! Keeps a row usable while the layers under its open picker block the rest of the window.

use super::super::*;
use std::{cell::Cell, rc::Rc};

/// Draws `child` in its own place but above those layers, and records where it is, so that
/// a press on it does not count as a press outside the picker. It stays clipped by whatever
/// scrolls it, which `deferred` alone would not do.
pub(in crate::board) struct Raised {
    /// The row inside `Clipped`, which is laid out here and drawn later.
    child: Option<AnyElement>,
    mask: Mask,
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl Raised {
    pub(in crate::board) fn new(child: impl IntoElement, bounds: Rc<Cell<Bounds<Pixels>>>) -> Self {
        let mask = Mask::default();
        let clipped = Clipped {
            child: child.into_any_element(),
            mask: mask.clone(),
        };
        Self {
            child: Some(clipped.into_any_element()),
            mask,
            bounds,
        }
    }
}

type Mask = Rc<Cell<Option<ContentMask<Pixels>>>>;

struct Clipped {
    child: AnyElement,
    mask: Mask,
}

impl Element for Raised {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let child = self.child.as_mut().expect("laid out once");
        (child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        let mask = window.content_mask();
        self.bounds.set(bounds.intersect(&mask.bounds));
        self.mask.set(Some(mask));
        let child = self.child.take().expect("prepainted once");
        let offset = window.element_offset();
        window.defer_draw(child, offset, 3, None);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

impl Element for Clipped {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(self.mask.get(), |window| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(self.mask.get(), |window| self.child.paint(window, cx));
    }
}
