//! Where each scrolling box is scrolled to, per monitor and surface.
//!
//! A box is known by its `key`, else by its place in the tree, and its position is kept in whole pixels beside the part of a
//! pixel a finger has moved and not yet shown.
use super::change::Change;
use cranky_events::core::{ScrollSource, SurfaceKind};
use cranky_primitives::MonitorId;
use cranky_primitives::numeric::f64_to_i64;
use cranky_render::layout_engine::domain::RenderNode;
use cranky_render::vdom::domain::NodeRef;
use std::collections::{HashMap, HashSet};

/// The pixels a wheel moves a box per unit of its amount, so that a notch of 15 moves 60.
const PIXELS_PER_WHEEL_UNIT: f64 = 4.0;

/// One scroll of one box, as the pointer asked for it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BoxScroll {
    monitor: MonitorId,
    surface: SurfaceKind,
    node_ref: NodeRef,
    pixels: f64,
}

impl BoxScroll {
    /// A scroll of the box `node_ref` names on the surface `spot` names, by `amount` as `source`
    /// reports it: a finger moves the box that many pixels, a wheel four times as many.
    #[must_use]
    pub(crate) fn new(
        spot: (&MonitorId, SurfaceKind),
        node_ref: NodeRef,
        turned: (ScrollSource, f64),
    ) -> Self {
        let pixels = match turned.0 {
            ScrollSource::Wheel => turned.1 * PIXELS_PER_WHEEL_UNIT,
            ScrollSource::Finger => turned.1,
        };
        Self {
            monitor: spot.0.clone(),
            surface: spot.1,
            node_ref,
            pixels,
        }
    }

    /// The monitor the box is on.
    #[must_use]
    pub(crate) const fn monitor(&self) -> &MonitorId {
        &self.monitor
    }

    /// The surface the box is on.
    #[must_use]
    pub(crate) const fn surface(&self) -> SurfaceKind {
        self.surface
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Offset {
    pixels: i32,
    fraction: f64,
}

impl Offset {
    /// Moves the content of `node`, which is placed at this offset, `distance` pixels further,
    /// held inside what it has to show.
    fn move_by(&mut self, node: &mut RenderNode, distance: f64) -> Change {
        let total = self.fraction + distance;
        let whole = i32::try_from(f64_to_i64(total.trunc())).unwrap_or(0);
        let hidden = node.hidden_below().unwrap_or(0);
        let end = self.pixels.saturating_add(hidden).max(0);
        let wanted = self.pixels.saturating_add(whole);
        let next = wanted.clamp(0, end);
        self.fraction = if wanted == next { total.fract() } else { 0.0 };
        let moved = next.saturating_sub(self.pixels);
        self.pixels = next;
        node.scroll_content(moved);
        if moved == 0 {
            Change::Unchanged
        } else {
            Change::Changed
        }
    }

    /// Places the box `node_ref` names in `tree` at this offset; false when the tree has none.
    fn place_in(&mut self, tree: &mut RenderNode, node_ref: &NodeRef) -> bool {
        let node = tree.scroll_box_mut(node_ref);
        let found = node.is_some();
        if let Some(node) = node {
            self.place(node);
        }
        found
    }

    /// Places the content of `node`, freshly laid out, at this offset, pulled back when the
    /// content has become shorter.
    fn place(&mut self, node: &mut RenderNode) {
        let length = node.hidden_below().unwrap_or(0).max(0);
        self.pixels = self.pixels.min(length);
        node.scroll_content(self.pixels);
    }
}

/// The scroll positions of the boxes of every surface.
#[derive(Debug, Default)]
pub struct ScrollPositions {
    surfaces: HashMap<(MonitorId, SurfaceKind), HashMap<NodeRef, Offset>>,
}

impl ScrollPositions {
    /// Moves the boxes of a freshly laid out `tree` of the surface `spot` names to where they were
    /// scrolled to, forgetting those that are gone.
    pub(crate) fn apply(&mut self, spot: (&MonitorId, SurfaceKind), tree: &mut RenderNode) {
        let Some(boxes) = self.surfaces.get_mut(&(spot.0.clone(), spot.1)) else {
            return;
        };
        boxes.retain(|node_ref, offset| offset.place_in(tree, node_ref));
    }

    /// [`Self::apply`] for the floating surface `spot` names, whose positions are forgotten when
    /// it has no tree: it has closed.
    pub(crate) fn apply_floating(
        &mut self,
        spot: (&MonitorId, SurfaceKind),
        tree: Option<&mut RenderNode>,
    ) {
        match tree {
            Some(tree) => self.apply(spot, tree),
            None => self.forget(spot),
        }
    }

    /// Scrolls a box of `tree`, which is already placed, and tells whether anything moved.
    pub(crate) fn scroll(&mut self, tree: &mut RenderNode, wheel: &BoxScroll) -> Change {
        let Some(node) = tree.scroll_box_mut(&wheel.node_ref) else {
            return Change::Unchanged;
        };
        let spot = (wheel.monitor.clone(), wheel.surface);
        let boxes = self.surfaces.entry(spot).or_default();
        let offset = boxes.entry(wheel.node_ref.clone()).or_default();
        offset.move_by(node, wheel.pixels)
    }

    /// Forgets the positions of the surface `spot` names, which has closed.
    pub(crate) fn forget(&mut self, spot: (&MonitorId, SurfaceKind)) {
        self.surfaces.remove(&(spot.0.clone(), spot.1));
    }

    /// Forgets the positions of the monitors not in `live`.
    pub(crate) fn retain_monitors(&mut self, live: &HashSet<MonitorId>) {
        self.surfaces.retain(|(id, _), _| live.contains(id));
    }
}
