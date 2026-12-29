//! Where a floating surface anchors: the parent it hangs from, the module bounds it is placed
//! against and the conflicts with the surfaces already shown.
use super::floating_lifecycle::{TeardownCause, teardown_floating};
use super::popup_placement::PopupPlacement;
use super::state::WaylandState;
use super::tooltip_anchor::resolve_tooltip_anchor;
use super::types::WaylandBar;
use cranky_config::domain::Visibility;
use cranky_primitives::geometry::{Position, Rect, Size};
use cranky_primitives::{ModuleId, MonitorId};
use cranky_render::layout_engine::domain::{
    FloatingKind, OpeningPopup, PopupExclusivity, PopupTarget, ShowFloating,
};
use wayland_protocols::xdg::shell::client::xdg_surface::XdgSurface;
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1;

/// What a new `xdg_popup` gets parented to: the bar's own layer surface for
/// one owned by a module embedded directly in the bar tree, or another
/// floating surface's own `xdg_surface` for one nested inside it (decision
/// 7). Only the top-level case calls `zwlr_layer_surface_v1.get_popup` —
/// wlr-layer-shell only associates the popup that is the layer surface's
/// direct child that way; a nested popup names its parent via
/// `xdg_surface.get_popup(Some(parent), ...)` instead.
pub(super) enum FloatingParentRole {
    Layer(ZwlrLayerSurfaceV1),
    Popup(XdgSurface),
}

pub(super) struct AnchorInfo {
    pub(crate) bar_scale: i32,
    pub(crate) parent_role: FloatingParentRole,
    pub(crate) anchor_x: i32,
    pub(crate) anchor_y: i32,
    pub(crate) anchor_w: i32,
    pub(crate) anchor_h: i32,
    pub(crate) target_monitor_id: MonitorId,
    /// Which way the surface opens from the bar, and how its offset reads on screen.
    pub(super) placement: PopupPlacement,
}

pub(super) fn handle_conflicts(
    state: &mut WaylandState,
    target: &PopupTarget,
    ancestor_kinds: &[FloatingKind],
) {
    let behavior = state.hub.config_rx().borrow().popup().behavior();
    let active_targets: Vec<PopupTarget> = state
        .floating_surfaces
        .keys()
        .filter_map(|kind| match kind {
            FloatingKind::Popup(popup_target) => Some(popup_target.clone()),
            _ => None,
        })
        .collect();
    let ancestor_targets: Vec<PopupTarget> = ancestor_kinds
        .iter()
        .filter_map(|kind| match kind {
            FloatingKind::Popup(popup_target) => Some(popup_target.clone()),
            _ => None,
        })
        .collect();
    let conflicts = PopupExclusivity::compute_conflicts(
        &active_targets,
        OpeningPopup::new(target, &ancestor_targets),
        behavior,
    );
    for conf in conflicts {
        teardown_floating(state, &FloatingKind::Popup(conf), TeardownCause::External);
    }
}

/// Where `request`'s surface anchors and what it is parented to, or `None`
/// while its owner's bar or parent surface does not exist.
pub(super) fn resolve_anchor(state: &WaylandState, request: &ShowFloating) -> Option<AnchorInfo> {
    match request.kind() {
        FloatingKind::Tooltip => resolve_tooltip_anchor(state),
        FloatingKind::Popup(target) | FloatingKind::Panel(target) => {
            module_anchor(state, request, target)
        }
    }
}

/// Where a popup or panel owned by `target` anchors: on its module's place
/// in the bar `target` names on its monitor, which must be shown, or in the floating surface it nests in.
fn module_anchor(
    state: &WaylandState,
    request: &ShowFloating,
    target: &PopupTarget,
) -> Option<AnchorInfo> {
    let monitor = target.monitor_id();
    let bar = state
        .bar_on(target.bar(), monitor)
        .filter(|bar| bar.visibility == Visibility::Shown)?;
    let (parent_role, placement) = match request.parent() {
        None => bar_parent(bar, target.module_id()),
        Some(parent_kind) => floating_parent(state, parent_kind, target.module_id())?,
    };
    let popup_placement = popup_placement(state, request, target);
    let bounds = anchored_bounds(request, (bar.body(), placement), popup_placement);
    Some(AnchorInfo {
        bar_scale: bar.scale,
        parent_role,
        anchor_x: bounds.x,
        anchor_y: bounds.y,
        anchor_w: bounds.width,
        anchor_h: bounds.height,
        target_monitor_id: monitor.clone(),
        placement: popup_placement,
    })
}

/// What `request`'s surface anchors on: the module at `placement` in the bar that lies at
/// `body` on its surface, or the bar's column there for a popup of a module of the bar.
fn anchored_bounds(
    request: &ShowFloating,
    (body, placement): (Rect, Option<ChildPlacement>),
    popup_placement: PopupPlacement,
) -> ModuleAnchorBounds {
    let (bar_width, bar_height) = (to_i32(body.width()), to_i32(body.height()));
    let bounds = compute_module_bounds(placement, request.anchor_rect(), bar_height);
    match anchor_extent(request) {
        AnchorExtent::Exact => bounds,
        AnchorExtent::BarColumn => popup_placement
            .column(bounds, (bar_width, bar_height))
            .moved(*body.position()),
    }
}

/// How `request`'s surface opens from its bar: away from the bar's edge for a popup owned by a
/// module of the bar itself, and as below a top bar for a panel or a popup nested in another
/// floating surface.
fn popup_placement(
    state: &WaylandState,
    request: &ShowFloating,
    target: &PopupTarget,
) -> PopupPlacement {
    match anchor_extent(request) {
        AnchorExtent::Exact => PopupPlacement::top(),
        AnchorExtent::BarColumn => {
            PopupPlacement::new(state.bar_edge(target.bar(), target.monitor_id()))
        }
    }
}

/// A top-level popup's parent, `bar`'s layer surface, and where `module_id`
/// sits in the bar.
fn bar_parent(
    bar: &WaylandBar,
    module_id: ModuleId,
) -> (FloatingParentRole, Option<ChildPlacement>) {
    let placement = bar.canvas.children.placement(module_id);
    (
        FloatingParentRole::Layer(bar.layer_surface.clone()),
        placement,
    )
}

/// A nested popup's parent, the `xdg_surface` of floating surface
/// `parent_kind`, and where `module_id` sits in it; `None` while that
/// surface does not exist.
fn floating_parent(
    state: &WaylandState,
    parent_kind: &FloatingKind,
    module_id: ModuleId,
) -> Option<(FloatingParentRole, Option<ChildPlacement>)> {
    let floating = state.floating_surfaces.get(parent_kind)?;
    let role = FloatingParentRole::Popup(floating.xdg_surface.clone());
    Some((role, floating.children.placement(module_id)))
}

/// How much of its parent `request`'s surface anchors on: the exact rect for
/// a panel or a nested popup, the bar's column for a top-level popup.
const fn anchor_extent(request: &ShowFloating) -> AnchorExtent {
    if matches!(request.kind(), FloatingKind::Panel(_)) || request.parent().is_some() {
        AnchorExtent::Exact
    } else {
        AnchorExtent::BarColumn
    }
}

pub(super) fn to_i32(val: u32) -> i32 {
    i32::try_from(val).unwrap_or(i32::MAX)
}

/// Where an embedded child sits inside its parent (a bar or a floating
/// surface), whether on its own subsurface or composited as a layer: its
/// logical origin, and its buffer size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ChildPlacement {
    x: i32,
    y: i32,
    size: Size,
}

impl ChildPlacement {
    pub(super) const fn new(x: i32, y: i32, size: Size) -> Self {
        Self { x, y, size }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ModuleAnchorBounds {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) width: i32,
    pub(super) height: i32,
}

impl ModuleAnchorBounds {
    /// These bounds with the bar at `origin` on its surface, not at its corner.
    pub(super) const fn moved(self, origin: Position) -> Self {
        Self {
            x: self.x.saturating_add(origin.x()),
            y: self.y.saturating_add(origin.y()),
            ..self
        }
    }
}

/// How much of its parent a floating surface's anchor covers vertically.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AnchorExtent {
    /// The exact rect: used by panels, and by any popup nested inside another
    /// floating surface (decision 7's "translate a child's anchor rect from its
    /// subsurface coordinates into the parent popup's space").
    Exact,
    /// The bar-popup convention: a fixed-height column spanning the whole bar
    /// regardless of click position.
    BarColumn,
}

/// Where a floating surface anchors on its parent, exactly: the child's
/// placement offset by `anchor_rect`, either alone, or a thin `default_h`
/// column at the origin without both.
pub(super) fn compute_module_bounds(
    placement: Option<ChildPlacement>,
    anchor_rect: Option<Rect>,
    default_h: i32,
) -> ModuleAnchorBounds {
    match (placement, anchor_rect) {
        (Some(child), Some(rect)) => ModuleAnchorBounds::of_rect(rect).offset_by(child),
        (Some(child), None) => ModuleAnchorBounds::of_child(child),
        (None, Some(rect)) => ModuleAnchorBounds::of_rect(rect),
        (None, None) => ModuleAnchorBounds {
            x: 0,
            y: 0,
            width: 1,
            height: default_h,
        },
    }
}

impl ModuleAnchorBounds {
    /// Exactly `rect`.
    fn of_rect(rect: Rect) -> Self {
        Self {
            x: rect.x(),
            y: rect.y(),
            width: to_i32(rect.width()),
            height: to_i32(rect.height()),
        }
    }

    /// The whole of `child`: its origin and its buffer size.
    fn of_child(child: ChildPlacement) -> Self {
        Self {
            x: child.x,
            y: child.y,
            width: to_i32(child.size.width()),
            height: to_i32(child.size.height()),
        }
    }

    /// These bounds moved by `child`'s origin.
    const fn offset_by(self, child: ChildPlacement) -> Self {
        Self {
            x: child.x.saturating_add(self.x),
            y: child.y.saturating_add(self.y),
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ChildPlacement, ModuleAnchorBounds, compute_module_bounds, to_i32};
    use crate::adapters::wayland::popup_placement::PopupPlacement;
    use cranky_primitives::geometry::{Position, Rect, Size};

    /// `bounds` stretched across the whole 24-high column of a top bar.
    fn column(bounds: ModuleAnchorBounds) -> ModuleAnchorBounds {
        PopupPlacement::top().column(bounds, (0, 24))
    }

    #[test]
    fn precise_bounds_offset_anchor_rect_by_child_origin() {
        let placement = ChildPlacement::new(30, 10, Size::new(4, 4));
        let rect = Rect::new(Position::new(2, 3), Size::new(5, 6));
        let bounds = compute_module_bounds(Some(placement), Some(rect), 24);
        assert_eq!(
            (bounds.x, bounds.y, bounds.width, bounds.height),
            (32, 13, 5, 6)
        );
        let bounds = compute_module_bounds(Some(placement), None, 24);
        assert_eq!(
            (bounds.x, bounds.y, bounds.width, bounds.height),
            (30, 10, 4, 4)
        );
    }

    #[test]
    fn bar_bounds_span_bar_height_from_top() {
        let placement = ChildPlacement::new(30, 10, Size::new(4, 4));
        let bounds = column(compute_module_bounds(Some(placement), None, 24));
        assert_eq!(
            (bounds.x, bounds.y, bounds.width, bounds.height),
            (30, 0, 4, 24)
        );
    }

    #[test]
    fn bar_bounds_with_anchor_rect_keep_rect_x_and_span_bar_height() {
        let placement = ChildPlacement::new(30, 10, Size::new(4, 4));
        let rect = Rect::new(Position::new(2, 3), Size::new(5, 6));
        let bounds = column(compute_module_bounds(Some(placement), Some(rect), 24));
        assert_eq!(
            (bounds.x, bounds.y, bounds.width, bounds.height),
            (32, 0, 5, 24)
        );
    }

    #[test]
    fn bounds_without_placement_use_the_anchor_rect_alone() {
        let rect = Rect::new(Position::new(2, 3), Size::new(5, 6));
        let bounds = compute_module_bounds(None, Some(rect), 24);
        assert_eq!(
            (bounds.x, bounds.y, bounds.width, bounds.height),
            (2, 3, 5, 6)
        );
        let bounds = column(compute_module_bounds(None, Some(rect), 24));
        assert_eq!(
            (bounds.x, bounds.y, bounds.width, bounds.height),
            (2, 0, 5, 24)
        );
    }

    #[test]
    fn bounds_without_placement_or_rect_fall_back_to_a_thin_bar_column() {
        for bounds in [
            compute_module_bounds(None, None, 24),
            column(compute_module_bounds(None, None, 24)),
        ] {
            assert_eq!(
                (bounds.x, bounds.y, bounds.width, bounds.height),
                (0, 0, 1, 24)
            );
        }
    }

    #[test]
    fn to_i32_overflow_falls_back_to_i32_max() {
        let overflowing = u32::MAX;
        assert_eq!(to_i32(overflowing), i32::MAX);
    }

    #[test]
    fn to_i32_in_range_value_round_trips() {
        assert_eq!(to_i32(42), 42);
    }
}
