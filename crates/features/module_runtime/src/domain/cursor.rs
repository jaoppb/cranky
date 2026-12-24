//! Which cursor the element under the pointer asks for.
//!
//! A declared `cursor` (inherited, as in CSS) wins. Without one, the innermost element that does
//! something decides: a slider with an `on_change` resizes along its axis (and grabs while it is
//! dragged), and an element with a click action shows the hand. Everything else is the arrow.
use super::pointer_handler::PointerHandler;
use cranky_events::core::{PointerEvent, SurfaceKind};
use cranky_primitives::MonitorId;
use cranky_primitives::cursor::CursorShape;
use cranky_primitives::geometry::{Position, Rect};
use cranky_render::layout_engine::domain::RenderNode;
use cranky_render::styling::domain::Orientation;
use cranky_render::vdom::domain::UiAction;
use std::collections::HashSet;

/// Where the pointer is on one of the module's surfaces.
#[derive(Debug, Clone)]
struct Spot {
    monitor_id: MonitorId,
    surface: SurfaceKind,
    pos: Position,
}

/// Follows the pointer over a module and remembers the cursor last asked for, so that nothing is
/// sent, or allocated, while it stays the same.
#[derive(Debug, Default)]
pub(crate) struct CursorTracker {
    spot: Option<Spot>,
    sent: Option<CursorShape>,
}

impl CursorTracker {
    /// Follows `event` on `monitor_id`. Entering or leaving a surface forgets the cursor sent,
    /// since the display resets it there.
    pub(crate) fn track(&mut self, monitor_id: &MonitorId, event: &PointerEvent) {
        match *event {
            PointerEvent::PointerEnter { surface, pos } => {
                self.sent = None;
                self.place(monitor_id, (surface, pos));
            }
            PointerEvent::PointerMotion { surface, pos }
            | PointerEvent::ButtonPress { surface, pos, .. }
            | PointerEvent::ButtonRelease { surface, pos, .. } => {
                self.place(monitor_id, (surface, pos));
            }
            PointerEvent::PointerLeave { surface } => self.leave(monitor_id, surface),
            PointerEvent::Click { .. } | PointerEvent::Scroll { .. } => {}
        }
    }

    fn place(&mut self, monitor_id: &MonitorId, (surface, pos): (SurfaceKind, Position)) {
        if let Some(spot) = &mut self.spot
            && spot.monitor_id == *monitor_id
        {
            spot.surface = surface;
            spot.pos = pos;
            return;
        }
        self.spot = Some(Spot {
            monitor_id: monitor_id.clone(),
            surface,
            pos,
        });
    }

    fn leave(&mut self, monitor_id: &MonitorId, surface: SurfaceKind) {
        let left = self
            .spot
            .as_ref()
            .is_some_and(|spot| spot.monitor_id == *monitor_id && spot.surface == surface);
        if left {
            self.spot = None;
            self.sent = None;
        }
    }

    /// The surface the pointer is over, if it is over one.
    pub(crate) fn over(&self) -> Option<(&MonitorId, SurfaceKind)> {
        self.spot
            .as_ref()
            .map(|spot| (&spot.monitor_id, spot.surface))
    }

    /// Remembers `shape` as sent, and gives the monitor to send it for when it differs from the
    /// last one.
    pub(crate) fn changed_to(&mut self, shape: CursorShape) -> Option<MonitorId> {
        if self.sent == Some(shape) {
            return None;
        }
        let monitor_id = self.spot.as_ref()?.monitor_id.clone();
        self.sent = Some(shape);
        Some(monitor_id)
    }

    pub(crate) fn retain_monitors(&mut self, live: &HashSet<MonitorId>) {
        if self
            .spot
            .as_ref()
            .is_some_and(|spot| !live.contains(&spot.monitor_id))
        {
            self.spot = None;
            self.sent = None;
        }
    }
}

impl PointerHandler {
    /// The cursor `tree` asks for where the pointer is, none when it is over no surface.
    pub(crate) fn cursor_shape(&self, tree: &RenderNode) -> Option<CursorShape> {
        let spot = self.cursor.spot.as_ref()?;
        let shape = self.sliders.dragged_track(&spot.monitor_id).map_or_else(
            || shape_at(tree, spot.pos),
            |track| dragging_shape(tree, track),
        );
        Some(shape)
    }
}

/// The cursor over `pos` of `tree`.
fn shape_at(tree: &RenderNode, pos: Position) -> CursorShape {
    let mut declared = None;
    let mut inferred = None;
    tree.for_each_hit(pos, &mut |node| {
        declared = node.style().cursor();
        inferred = inferred_shape(node).or(inferred);
    });
    declared.or(inferred).unwrap_or(CursorShape::Default)
}

/// The cursor while the slider whose track is `track` is dragged, wherever the pointer went: what
/// the slider declares, else the closed hand.
fn dragging_shape(tree: &RenderNode, track: Rect) -> CursorShape {
    let centre = |start: i32, length: u32| {
        start.saturating_add(i32::try_from(length / 2).unwrap_or(i32::MAX))
    };
    let middle = Position::new(
        centre(track.x(), track.width()),
        centre(track.y(), track.height()),
    );
    let mut declared = None;
    tree.for_each_hit(middle, &mut |node| declared = node.style().cursor());
    declared.unwrap_or(CursorShape::Grabbing)
}

/// The cursor `node` asks for by what it does, none when it does nothing.
fn inferred_shape(node: &RenderNode) -> Option<CursorShape> {
    let draggable = node
        .slider()
        .filter(|view| matches!(view.spec().on_change(), Some(UiAction::ScriptCall(_))));
    if let Some(view) = draggable {
        return Some(match view.orientation() {
            Orientation::Horizontal => CursorShape::EwResize,
            Orientation::Vertical => CursorShape::NsResize,
        });
    }
    node.on_click()
        .is_some_and(cranky_render::vdom::domain::ClickHandlers::takes_clicks)
        .then_some(CursorShape::Pointer)
}
