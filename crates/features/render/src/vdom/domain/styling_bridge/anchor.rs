//! Resolves an `InteractionContext`'s refs to absolute paths in one tree, once per tree rather than
//! once per node.
use crate::vdom::domain::{
    InteractionContext, NodePath, NodeRef, SurfaceSpace, VNode, resolve_segment,
};
use cranky_primitives::{Edge, MonitorFocus, Orientation};

/// The three interaction refs, pre-resolved into concrete absolute
/// `NodePath`s against one specific tree (`None` if a ref's keyed anchor no
/// longer exists in that tree), so each is resolved once per tree rather
/// than once per node visited while walking it.
#[derive(Debug)]
pub(crate) struct ResolvedInteraction {
    hovered: Option<NodePath>,
    active: Option<NodePath>,
    focused: Option<NodePath>,
    monitor_focus: MonitorFocus,
    bar_edge: Option<Edge>,
    bar_orientation: Option<Orientation>,
    dragged_fraction: Option<f32>,
    held_slider: Option<(NodePath, f32)>,
}

impl ResolvedInteraction {
    #[must_use]
    pub(crate) fn resolve(root: &VNode, surface: SurfaceSpace, ctx: &InteractionContext) -> Self {
        Self {
            hovered: ctx
                .hovered()
                .and_then(|node_ref| resolve_target_path(root, surface, node_ref)),
            active: ctx
                .active()
                .and_then(|node_ref| resolve_target_path(root, surface, node_ref)),
            focused: ctx
                .focused()
                .and_then(|node_ref| resolve_target_path(root, surface, node_ref)),
            monitor_focus: ctx.monitor_focus(),
            bar_edge: ctx.bar_edge(),
            bar_orientation: ctx.bar_orientation(),
            dragged_fraction: ctx.dragged_fraction(),
            held_slider: ctx.held_slider().and_then(|(node_ref, fraction)| {
                Some((resolve_target_path(root, surface, node_ref)?, *fraction))
            }),
        }
    }

    /// The edge of the bar the module sits in, if the interaction was made for a bar.
    #[must_use]
    pub(crate) const fn bar_edge(&self) -> Option<Edge> {
        self.bar_edge
    }

    /// The way the bar the module sits in runs, if the interaction was made for a bar.
    #[must_use]
    pub(crate) const fn bar_orientation(&self) -> Option<Orientation> {
        self.bar_orientation
    }

    #[must_use]
    pub(crate) const fn is_monitor_focused(&self) -> bool {
        self.monitor_focus.is_focused()
    }

    /// Whether `path` is the hovered node, or an ancestor of it.
    #[must_use]
    pub(crate) fn is_hovered_or_ancestor(&self, path: &NodePath) -> bool {
        self.hovered
            .as_ref()
            .is_some_and(|hovered_path| hovered_path.starts_with(path))
    }

    /// Whether `path` is the active node, or an ancestor of it.
    #[must_use]
    pub(crate) fn is_active_or_ancestor(&self, path: &NodePath) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active_path| active_path.starts_with(path))
    }

    /// How far along its range the slider at `path` shows instead of its value: where the drag
    /// has it if it is the pressed node, else where it is held after one.
    #[must_use]
    pub(crate) fn dragged_fraction(&self, path: &NodePath) -> Option<f32> {
        let pressed = self.active.as_ref() == Some(path);
        let held = self
            .held_slider
            .as_ref()
            .filter(|(held, _)| held == path)
            .map(|(_, fraction)| *fraction);
        self.dragged_fraction.filter(|_| pressed).or(held)
    }

    /// Whether `path` is exactly the focused node (focus never bubbles).
    #[must_use]
    pub(crate) fn is_focused(&self, path: &NodePath) -> bool {
        self.focused.as_ref() == Some(path)
    }
}

/// Turns a captured `NodeRef` into a concrete absolute `NodePath` in `root`,
/// or `None` if one of its keyed levels can no longer be found there, or if
/// the ref was captured in a different surface than `root` belongs to (a
/// popup's hover must never resolve against the bar's tree, and vice versa).
fn resolve_target_path(
    root: &VNode,
    surface: SurfaceSpace,
    node_ref: &NodeRef,
) -> Option<NodePath> {
    if node_ref.relative_path().surface() != surface {
        return None;
    }
    let mut node = root;
    let mut path = NodePath::root_in(surface);
    for segment in node_ref.anchor() {
        (node, path) = resolve_segment(node, path, segment)?;
    }
    Some(path.extend(node_ref.relative_path()))
}
