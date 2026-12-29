//! Showing and hiding a floating surface: the Wayland objects of a new one (its surface,
//! `xdg_surface` and `xdg_popup`, the seat grab a popup takes and its pointer route), what one show
//! hands to Wayland once its anchor is resolved, its positioner, and composite mode, where embedded
//! children's pixels are blended into the surface's own shm buffer instead of living on their own
//! subsurfaces.
use super::floating_anchor::{AnchorInfo, FloatingParentRole, handle_conflicts, resolve_anchor};
use super::floating_lifecycle::{
    TeardownCause, commit_surface, create_new_floating, teardown_floating, update_existing_floating,
};
use super::input_region::{is_click_through, set_empty_input_region};
use super::state::WaylandState;
use super::surface_handler::{Conversion, convert_floating, floating_embed};
use super::types::FloatingSurface;
use crate::composite::{PixelsMut, PointerTarget};
use crate::ports::DisplayServerError;
use cranky_events::core::SurfaceKind;
use cranky_primitives::PopupOffset;
use cranky_primitives::render::RenderBuffer;
use cranky_render::layout_engine::domain::popup::ancestors;
use cranky_render::layout_engine::domain::{FloatingKind, ShowFloating};
use wayland_client::QueueHandle;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::xdg::shell::client::xdg_popup::XdgPopup;
use wayland_protocols::xdg::shell::client::xdg_positioner::XdgPositioner;
use wayland_protocols::xdg::shell::client::xdg_surface::XdgSurface;
use wayland_protocols::xdg::shell::client::xdg_wm_base::XdgWmBase;

/// Shows or updates a floating surface. This is placement and blitting
/// only — layout and painting happen once, in the module that owns the
/// content, before this is ever called. `parent` is the floating surface
/// this one nests inside (decision 7), if any, fixed for `kind`'s whole
/// life on first show.
pub(super) fn show_floating(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    request: ShowFloating,
) -> Result<(), DisplayServerError> {
    let Some(ancestor_kinds) = nesting_ancestors(state, &request) else {
        return Ok(());
    };
    if let FloatingKind::Popup(target) = request.kind() {
        handle_conflicts(state, target, &ancestor_kinds);
    }
    let Some(anchor) = resolve_anchor(state, &request) else {
        return Ok(());
    };
    let placement = floating_placement(state, &request, anchor);
    let (kind, parent, buffer) = request.into_surface();
    let frame = FloatingFrame {
        kind,
        parent,
        buffer,
        placement,
    };
    if state.floating_surfaces.contains_key(&frame.kind) {
        fit_children_to_embed(state, queue_handle, &frame.kind);
        update_existing_floating(state, queue_handle, frame)
    } else {
        create_new_floating(state, queue_handle, frame)
    }
}

/// Converts the children of the open floating surface `kind` when the `paint` resolved for it now
/// is not the form it holds them in: a reload, or a `focused` rule, changed it.
fn fit_children_to_embed(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    kind: &FloatingKind,
) {
    let embed = floating_embed(state, kind);
    let held = state
        .floating_surfaces
        .get(kind)
        .map(|floating| floating.children.paint());
    if held.is_some_and(|held| held != embed) {
        convert_floating(state, kind, &Conversion::new(embed, queue_handle));
    }
}

/// The floating surfaces `request`'s surface nests in, nearest first, or
/// `None` (logged) when its parents loop back to it.
fn nesting_ancestors(state: &WaylandState, request: &ShowFloating) -> Option<Vec<FloatingKind>> {
    let parent_of = |child_kind: &FloatingKind| -> Option<FloatingKind> {
        if child_kind == request.kind() {
            request.parent().cloned()
        } else {
            state
                .floating_surfaces
                .get(child_kind)
                .and_then(|floating| floating.parent.clone())
        }
    };
    let Ok(ancestor_kinds) = ancestors(request.kind(), parent_of) else {
        tracing::warn!(kind = ?request.kind(), "popup nesting cycle detected, dropping");
        return None;
    };
    Some(ancestor_kinds)
}

/// Where `request`'s surface goes once anchored at `anchor`: its logical
/// size and its own offset, else a popup's configured one.
fn floating_placement(
    state: &WaylandState,
    request: &ShowFloating,
    anchor: AnchorInfo,
) -> FloatingPlacement {
    let configured = match request.kind() {
        FloatingKind::Popup(target) => request.offset().unwrap_or_else(|| {
            state
                .popup_config_for(target.bar(), target.monitor_id())
                .offset()
        }),
        _ => request.offset().unwrap_or_default(),
    };
    let effective_offset = anchor.placement.offset(configured);
    FloatingPlacement {
        anchor,
        text_w: i32::try_from(request.logical_size().width()).unwrap_or(1),
        text_h: i32::try_from(request.logical_size().height()).unwrap_or(1),
        offset: effective_offset,
    }
}

pub(super) fn hide_floating(state: &mut WaylandState, kind: &FloatingKind) {
    for bar in &mut state.bars {
        bar.canvas.debut.forget(kind);
    }
    // The module closed its own popup/panel — it already knows, so its own
    // owner gets no dismissal notice; any nested descendant still does
    // (decision 7), the same as every other teardown path.
    teardown_floating(state, kind, TeardownCause::OwnerClosed);
}

/// The globals a floating surface is created from, and its queue.
pub(super) struct FloatingGlobals<'a> {
    pub(super) xdg_wm_base: &'a XdgWmBase,
    pub(super) compositor: &'a WlCompositor,
    pub(super) queue_handle: &'a QueueHandle<WaylandState>,
}

/// The protocol objects of one floating surface.
pub(super) struct PopupObjects {
    pub(super) surface: WlSurface,
    pub(super) xdg_surface: XdgSurface,
    pub(super) xdg_popup: XdgPopup,
}

impl FloatingGlobals<'_> {
    /// A surface at `frame`'s anchor scale, click-through for a tooltip,
    /// with an `xdg_popup` placed by `positioner`.
    pub(super) fn open_popup(
        &self,
        frame: &FloatingFrame,
        positioner: &XdgPositioner,
    ) -> PopupObjects {
        let anchor_info = &frame.placement.anchor;
        let surface = self.compositor.create_surface(self.queue_handle, ());
        surface.set_buffer_scale(anchor_info.bar_scale);
        if is_click_through(&frame.kind) {
            set_empty_input_region(self.compositor, &surface, self.queue_handle);
        }
        let xdg_surface = self
            .xdg_wm_base
            .get_xdg_surface(&surface, self.queue_handle, ());
        // A popup nested inside another floating surface (decision 7) names its
        // parent directly; a top-level one leaves it unset and relies on
        // `zwlr_layer_surface_v1.get_popup` instead.
        let parent_xdg_surface = match &anchor_info.parent_role {
            FloatingParentRole::Popup(parent_surface) => Some(parent_surface),
            FloatingParentRole::Layer(_) => None,
        };
        let xdg_popup =
            xdg_surface.get_popup(parent_xdg_surface, positioner, self.queue_handle, ());
        PopupObjects {
            surface,
            xdg_surface,
            xdg_popup,
        }
    }
}

/// Grabs the seat for a new popup of `kind`, with the last button serial;
/// nothing else grabs, nor anything without a seat or a serial.
pub(super) fn grab_popup(state: &WaylandState, kind: &FloatingKind, xdg_popup: &XdgPopup) {
    if let FloatingKind::Popup(_) = kind
        && let (Some(seat), Some(serial)) = (state.seat.as_ref(), state.last_button_serial)
    {
        xdg_popup.grab(seat, serial.value());
    }
}

/// Where pointer events on `frame`'s surface go: its owner on the anchor's
/// monitor, for a popup or panel; a tooltip gets none.
pub(super) fn pointer_route(frame: &FloatingFrame) -> Option<PointerTarget> {
    let monitor = frame.placement.anchor.target_monitor_id.clone();
    match &frame.kind {
        FloatingKind::Popup(target) => Some((target.module_id(), monitor, SurfaceKind::Popup)),
        FloatingKind::Panel(target) => Some((target.module_id(), monitor, SurfaceKind::Panel)),
        FloatingKind::Tooltip => None,
    }
}

/// Everything the positioner needs to place a floating surface — no rendering
/// information, since the module already painted its buffer, whose own
/// physical (scaled) size the surface takes. `anchor` is where and on what it
/// is anchored; `text_w`/`text_h` are the logical size the positioner works
/// in.
pub(super) struct FloatingPlacement {
    pub(super) anchor: AnchorInfo,
    pub(super) text_w: i32,
    pub(super) text_h: i32,
    pub(super) offset: PopupOffset,
}

/// One frame of a floating surface, ready for Wayland: which surface it is
/// and the one it nests in (decision 7), the pixels its owner painted, and
/// where they go.
pub(super) struct FloatingFrame {
    pub(super) kind: FloatingKind,
    pub(super) parent: Option<FloatingKind>,
    pub(super) buffer: RenderBuffer,
    pub(super) placement: FloatingPlacement,
}

/// Blends `floating.base` plus every child layer into the shm back buffer,
/// then commits it, but only once the first configure has arrived. Before
/// that, the blend waits in the back slot, which the configure handler
/// attaches.
pub(super) fn repaint(floating: &mut FloatingSurface, bar_scale: i32) {
    let size = floating.size;
    let mut pixels = PixelsMut::new(floating.shm_buffer.mmap_mut(), size);
    pixels.copy_from(floating.base.data());
    if let Some(layers) = floating.children.layers() {
        pixels.blend_layers(layers, bar_scale);
    }
    if floating.configure.is_configured() {
        commit_surface(floating, bar_scale);
    }
}

/// A positioner for `placement`: its logical size, on the side of its anchor rect its anchor's
/// placement names (below it for a top bar), shifted by its offset.
pub(super) fn create_positioner(
    xdg_wm_base: &XdgWmBase,
    queue_handle: &QueueHandle<WaylandState>,
    placement: &FloatingPlacement,
) -> XdgPositioner {
    let (anchor_info, offset) = (&placement.anchor, placement.offset);
    let positioner = xdg_wm_base.create_positioner(queue_handle, ());
    positioner.set_size(placement.text_w.max(1), placement.text_h.max(1));
    positioner.set_anchor_rect(
        anchor_info.anchor_x,
        anchor_info.anchor_y,
        anchor_info.anchor_w.max(1),
        anchor_info.anchor_h.max(1),
    );
    positioner.set_anchor(anchor_info.placement.anchor());
    positioner.set_gravity(anchor_info.placement.gravity());
    positioner.set_offset(offset.dx(), offset.dy());
    positioner.set_constraint_adjustment(anchor_info.placement.adjustment());
    positioner
}

#[cfg(test)]
mod floating_composite_tests {
    use super::*;
    use crate::adapters::wayland::children::Children;
    use crate::adapters::wayland::floating_anchor::{AnchorInfo, FloatingParentRole};
    use crate::adapters::wayland::floating_lifecycle::{
        create_new_floating, update_existing_floating,
    };
    use crate::adapters::wayland::popup_placement::PopupPlacement;
    use crate::adapters::wayland::state::WaylandState;
    use crate::adapters::wayland::tests::fixture::{Fake, committed_bytes, popup_kind, solid};
    use crate::composite::CompositeLayers;
    use cranky_config::domain::Paint;
    use cranky_primitives::render::{ModuleFrame, PlacedBuffer, RenderBuffer};
    use cranky_primitives::{ModuleId, MonitorId, PopupOffset, Position, Size};

    const BASE: [u8; 4] = [5, 5, 5, 255];
    const CHILD: [u8; 4] = [1, 2, 3, 255];
    /// A 2×1 base with the child's 1×1 layer blended over its right pixel.
    const BLENDED: [u8; 8] = [5, 5, 5, 255, 1, 2, 3, 255];

    fn child_layers() -> CompositeLayers {
        let mut layers = CompositeLayers::default();
        layers.upsert(ModuleFrame::new(
            ModuleId::new(9),
            MonitorId::new("DP-1"),
            PlacedBuffer::new(Position::new(1, 0), solid(1, 1, CHILD)),
        ));
        layers
    }

    /// `base` as popup 1's owner frame, at its own size.
    fn frame(fake: &Fake, base: RenderBuffer) -> FloatingFrame {
        let anchor = AnchorInfo {
            bar_scale: 1,
            parent_role: FloatingParentRole::Popup(fake.xdg_surface()),
            anchor_x: 0,
            anchor_y: 0,
            anchor_w: 1,
            anchor_h: 1,
            target_monitor_id: MonitorId::new("DP-1"),
            placement: PopupPlacement::top(),
        };
        let placement = FloatingPlacement {
            anchor,
            text_w: 2,
            text_h: 1,
            offset: PopupOffset::default(),
        };
        FloatingFrame {
            kind: popup_kind(),
            parent: None,
            buffer: base,
            placement,
        }
    }

    #[test]
    fn repaint_blends_layers_over_base() {
        let fake = Fake::new();
        let mut floating = fake.floating(Size::new(2, 1), solid(2, 1, BASE));
        floating.children = Children::Composite(child_layers());
        floating.configure.mark_configured();

        repaint(&mut floating, 1);

        assert_eq!(committed_bytes(&mut floating.shm_buffer), BLENDED.to_vec());
    }

    #[test]
    fn repaint_after_configure_commits_and_swaps() {
        let fake = Fake::new();
        let mut floating = fake.floating(Size::new(2, 1), solid(2, 1, BASE));
        floating.children = Children::Composite(child_layers());
        floating.configure.mark_configured();
        let back = floating.shm_buffer.current_buffer().clone();

        repaint(&mut floating, 1);

        assert_ne!(
            floating.shm_buffer.current_buffer(),
            &back,
            "committed slot swapped out"
        );
        assert_eq!(committed_bytes(&mut floating.shm_buffer), BLENDED.to_vec());
    }

    #[test]
    fn repaint_before_configure_blends_back_slot_without_swap() {
        let fake = Fake::new();
        let mut floating = fake.floating(Size::new(2, 1), solid(2, 1, BASE));
        floating.children = Children::Composite(child_layers());
        let back = floating.shm_buffer.current_buffer().clone();

        repaint(&mut floating, 1);

        assert_eq!(
            floating.shm_buffer.current_buffer(),
            &back,
            "no commit/swap"
        );
        assert_eq!(floating.shm_buffer.mmap_mut().to_vec(), BLENDED.to_vec());
    }

    #[test]
    fn owner_update_before_configure_does_not_swap() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let kind = popup_kind();
        let mut floating = fake.floating(Size::new(2, 1), solid(2, 1, [0, 0, 0, 255]));
        floating.children = Children::Composite(child_layers());
        let back = floating.shm_buffer.current_buffer().clone();
        state.floating_surfaces.insert(kind.clone(), floating);
        let base = solid(2, 1, BASE);
        update_existing_floating(&mut state, &fake.queue_handle, frame(&fake, base))
            .expect("floating updated");

        let floating = state.floating_surfaces.get_mut(&kind).expect("floating");
        assert_eq!(
            floating.shm_buffer.current_buffer(),
            &back,
            "no commit/swap"
        );
        assert_eq!(floating.shm_buffer.mmap_mut().to_vec(), BLENDED.to_vec());
        fake.configure(&mut state, &kind);
        let floating = state.floating_surfaces.get_mut(&kind).expect("floating");
        assert_eq!(committed_bytes(&mut floating.shm_buffer), BLENDED.to_vec());
    }

    #[test]
    fn owner_resize_before_configure_blends_new_buffer_without_swap() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let kind = popup_kind();
        let mut floating = fake.floating(Size::new(1, 1), solid(1, 1, [0, 0, 0, 255]));
        floating.children = Children::Composite(child_layers());
        state.floating_surfaces.insert(kind.clone(), floating);
        let base = solid(2, 1, BASE);
        update_existing_floating(&mut state, &fake.queue_handle, frame(&fake, base))
            .expect("floating updated");
        fake.configure(&mut state, &kind);

        let floating = state.floating_surfaces.get_mut(&kind).expect("floating");
        assert!(floating.configure.is_configured());
        assert_eq!(committed_bytes(&mut floating.shm_buffer), BLENDED.to_vec());
    }

    #[test]
    fn create_new_floating_keeps_pending_children_on_error() {
        let fake = Fake::new();
        let unbinds: [fn(&mut WaylandState); 2] = [
            |state| state.xdg_wm_base = None,
            |state| state.compositor = None,
        ];
        for unbind in unbinds {
            let mut state = fake.state(Paint::Composite);
            unbind(&mut state);
            let kind = popup_kind();
            state.pending_children.insert(kind.clone(), child_layers());

            let result = create_new_floating(
                &mut state,
                &fake.queue_handle,
                frame(&fake, solid(2, 1, BASE)),
            );

            assert!(result.is_err());
            let pending = state.pending_children.get(&kind);
            assert!(
                pending
                    .and_then(|layers| layers.get(ModuleId::new(9)))
                    .is_some()
            );
        }
    }

    #[test]
    fn create_new_floating_applies_pending_children() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let kind = popup_kind();
        state.pending_children.insert(kind.clone(), child_layers());
        let base = solid(2, 1, BASE);

        create_new_floating(&mut state, &fake.queue_handle, frame(&fake, base.clone()))
            .expect("floating created");

        assert!(!state.pending_children.contains_key(&kind));
        let floating = state.floating_surfaces.get_mut(&kind).expect("floating");
        assert!(
            floating
                .children
                .composite_layers()
                .get(ModuleId::new(9))
                .is_some()
        );
        assert_eq!(floating.base, base);
        // Not configured yet, so nothing is committed: the blend waits in the
        // back buffer the xdg_surface configure handler attaches.
        assert_eq!(floating.shm_buffer.mmap_mut().to_vec(), BLENDED.to_vec());
    }

    #[test]
    fn update_existing_floating_keeps_layers_when_size_changes() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let kind = popup_kind();
        let mut floating = fake.floating(Size::new(1, 1), solid(1, 1, [0, 0, 0, 255]));
        floating.children = Children::Composite(child_layers());
        floating.configure.mark_configured();
        state.floating_surfaces.insert(kind.clone(), floating);
        let base = solid(2, 1, BASE);

        update_existing_floating(&mut state, &fake.queue_handle, frame(&fake, base.clone()))
            .expect("floating updated");

        let floating = state.floating_surfaces.get_mut(&kind).expect("floating");
        assert_eq!(floating.size, Size::new(2, 1));
        assert!(
            floating
                .children
                .composite_layers()
                .get(ModuleId::new(9))
                .is_some()
        );
        assert_eq!(floating.base, base);
        assert_eq!(committed_bytes(&mut floating.shm_buffer), BLENDED.to_vec());
    }

    #[test]
    fn failed_resize_keeps_base_matching_shm_size() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let kind = popup_kind();
        let mut floating = fake.floating(Size::new(1, 1), solid(1, 1, BASE));
        floating.configure.mark_configured();
        state.floating_surfaces.insert(kind.clone(), floating);
        state.shm = None;
        let base = solid(2, 1, BASE);
        let result = update_existing_floating(&mut state, &fake.queue_handle, frame(&fake, base));

        assert!(result.is_err());
        let floating = state.floating_surfaces.get(&kind).expect("floating");
        assert_eq!(floating.size, Size::new(1, 1));
        assert_eq!(*floating.base.size(), floating.size);
    }
}

#[cfg(test)]
mod floating_render_tests {
    use super::*;
    use crate::adapters::wayland::floating_anchor::{AnchorInfo, FloatingParentRole};
    use crate::adapters::wayland::popup_placement::PopupPlacement;
    use crate::adapters::wayland::tests::fixture::Fake;
    use cranky_config::domain::Paint;
    use cranky_primitives::{MonitorId, PopupOffset};
    use wayland_client::Proxy;

    const SET_SIZE: u16 = 1;
    const SET_ANCHOR_RECT: u16 = 2;
    const SET_OFFSET: u16 = 6;

    /// The positioner of a 0×5 placement at (3, 4), 0×7, shifted by
    /// (-2, 9), and every request sent to it as `(opcode, first words)`.
    fn positioned(fake: &Fake) -> Vec<(u16, [u32; 4])> {
        let state = fake.state(Paint::Composite);
        let xdg_wm_base = state.xdg_wm_base.as_ref().expect("xdg_wm_base");
        let anchor = AnchorInfo {
            bar_scale: 1,
            parent_role: FloatingParentRole::Popup(fake.xdg_surface()),
            anchor_x: 3,
            anchor_y: 4,
            anchor_w: 0,
            anchor_h: 7,
            target_monitor_id: MonitorId::new("DP-1"),
            placement: PopupPlacement::top(),
        };
        fake.requests();
        let placement = FloatingPlacement {
            anchor,
            text_w: 0,
            text_h: 5,
            offset: PopupOffset::new(-2, 9),
        };
        let positioner = create_positioner(xdg_wm_base, &fake.queue_handle, &placement);
        let object = positioner.id().protocol_id();
        let sent = fake.requests().into_iter();
        sent.filter(|request| request.object == object)
            .map(|request| (request.opcode, request.args))
            .collect()
    }

    #[test]
    fn positioner_carries_the_logical_size_the_anchor_rect_and_the_offset() {
        let fake = Fake::new();
        let sent = positioned(&fake);
        // Zero extents are raised to 1: a positioner rejects empty rects.
        assert!(sent.contains(&(SET_SIZE, [1, 5, 0, 0])), "{sent:?}");
        assert!(sent.contains(&(SET_ANCHOR_RECT, [3, 4, 1, 7])), "{sent:?}");
        let offset = [(-2_i32).cast_unsigned(), 9, 0, 0];
        assert!(sent.contains(&(SET_OFFSET, offset)), "{sent:?}");
    }
}
