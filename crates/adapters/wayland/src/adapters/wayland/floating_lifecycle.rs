//! The life of a floating surface: creating a new popup, panel or tooltip, updating an existing one
//! in place, and tearing one down together with its descendants.
use super::children::Children;
use super::dispatch_pointer::send;
use super::floating_anchor::{FloatingParentRole, to_i32};
use super::floating_surface::{
    FloatingFrame, FloatingGlobals, PopupObjects, create_positioner, grab_popup, pointer_route,
    repaint,
};
use super::state::{WaylandState, allocate_buffer, bound_global};
use super::surface_handler::{floating_embed, show_subsurfaces};
use super::types::FloatingSurface;
use crate::adapters::shm::{ShmBuffer, ShmSource};
use crate::composite::{CompositeLayers, PixelsMut};
use crate::ports::DisplayServerError;
use cranky_config::domain::PopupEmbed;
use cranky_events::core::{InteractionEvent, PointerEvent, SurfaceLifecycleEvent};
use cranky_primitives::render::ModuleFrame;
use cranky_render::layout_engine::domain::FloatingKind;
use cranky_render::layout_engine::domain::popup::descendants_deepest_first;
use wayland_client::QueueHandle;
use wayland_protocols::xdg::shell::client::xdg_positioner::XdgPositioner;

/// A new floating surface's frame with the Wayland objects already
/// allocated for it.
struct NewFloatingInfo {
    frame: FloatingFrame,
    shm_buffer: ShmBuffer,
    positioner: XdgPositioner,
}

pub(super) fn create_new_floating(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    frame: FloatingFrame,
) -> Result<(), DisplayServerError> {
    let shm = bound_global(state.shm.as_ref(), "SHM")?;
    let source = ShmSource::new(shm, state.app_env.xdg_runtime_dir().as_path());
    let shm_buffer = allocate_buffer(source, *frame.buffer.size(), queue_handle)?;
    let xdg_wm_base = bound_global(state.xdg_wm_base.as_ref(), "XDG WM Base")?;
    let positioner = create_positioner(xdg_wm_base, queue_handle, &frame.placement);
    setup_new_floating(
        state,
        queue_handle,
        NewFloatingInfo {
            frame,
            shm_buffer,
            positioner,
        },
    )
}

fn setup_new_floating(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    mut info: NewFloatingInfo,
) -> Result<(), DisplayServerError> {
    let embed = floating_embed(state, &info.frame.kind);
    let globals = FloatingGlobals {
        xdg_wm_base: bound_global(state.xdg_wm_base.as_ref(), "XDG WM Base")?,
        compositor: bound_global(state.compositor.as_ref(), "Compositor")?,
        queue_handle,
    };
    // Past every fallible step: claim children that rendered before this
    // surface existed. Blend only; the configure handler attaches it.
    let layers = state.pending_children.remove(&info.frame.kind);
    let (children, subsurface_frames) = opening_children(layers.unwrap_or_default(), embed);
    info.blend_initial_frame(&children);
    let objects = globals.open_popup(&info.frame, &info.positioner);
    grab_popup(state, &info.frame.kind, &objects.xdg_popup);
    if let FloatingParentRole::Layer(layer) = &info.frame.placement.anchor.parent_role {
        layer.get_popup(&objects.xdg_popup);
    }
    info.positioner.destroy();
    objects.surface.commit();
    if let Some(route) = pointer_route(&info.frame) {
        state.surface_to_id.insert(objects.surface.clone(), route);
    }
    let (kind, floating) = info.into_floating_surface(children, objects);
    state.floating_surfaces.insert(kind.clone(), floating);
    show_subsurfaces(state, queue_handle, (&kind, subsurface_frames));
    Ok(())
}

/// The children a new floating surface opens with, in the form `embed` names: the frames that
/// arrived before it as layers, or, for subsurfaces, as the frames to show on them
/// once it exists.
fn opening_children(layers: CompositeLayers, embed: PopupEmbed) -> (Children, Vec<ModuleFrame>) {
    match embed {
        PopupEmbed::Composite => (Children::Composite(layers), Vec::new()),
        PopupEmbed::Subsurface => (
            Children::new(PopupEmbed::Subsurface),
            layers.iter().cloned().collect(),
        ),
    }
}

impl NewFloatingInfo {
    /// Paints the frame's base, with `layers` blended over it at the
    /// anchor's scale, into the buffer's back slot.
    fn blend_initial_frame(&mut self, children: &Children) {
        let base = &self.frame.buffer;
        let mut pixels = PixelsMut::new(self.shm_buffer.mmap_mut(), *base.size());
        pixels.copy_from(base.data());
        if let Some(layers) = children.layers() {
            pixels.blend_layers(layers, self.frame.placement.anchor.bar_scale);
        }
    }

    /// The floating surface this frame becomes on `objects`, holding `children`, not configured
    /// yet; and its kind.
    fn into_floating_surface(
        self,
        children: Children,
        objects: PopupObjects,
    ) -> (FloatingKind, FloatingSurface) {
        let FloatingFrame {
            kind,
            parent,
            buffer: base,
            placement,
        } = self.frame;
        let floating = FloatingSurface {
            surface: objects.surface,
            xdg_surface: objects.xdg_surface,
            xdg_popup: objects.xdg_popup,
            shm_buffer: self.shm_buffer,
            size: *base.size(),
            reposition_token: 0,
            children,
            parent,
            base,
            configure: super::types::ConfigureGate::default(),
            scale: placement.anchor.bar_scale,
        };
        (kind, floating)
    }
}

/// Why a floating surface is torn down, which decides whether its own owner
/// is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TeardownCause {
    /// The owning module closed its own popup or panel: it already knows, so
    /// it gets no `PopupDismissed`/`PanelDismissed`.
    OwnerClosed,
    /// The bar the popup or panel sits on went away or was hidden (an output
    /// removed, a bar hidden, a reload): the owner survives it, so it is sent
    /// its dismissal like a compositor-driven close.
    BarClosed,
    /// Every other path (an exclusivity conflict, a compositor-driven
    /// `PopupDone`, Esc): the owner is sent its dismissal.
    External,
}

/// Tears down `kind` and every floating surface nested inside it (decision
/// 7), deepest first — destroying a non-topmost `xdg_popup` is a protocol
/// error, so a parent can never be removed before its own children are.
///
/// `cause` controls whether `kind` itself gets a
/// `PopupDismissed`/`PanelDismissed` sent back to its owning module (see
/// [`TeardownCause`]). Every descendant is always notified, regardless of
/// `cause`: its owner needs to clear its own
/// `popup_render_trees`/`panel_render_trees` cache and run its dismiss
/// handler, or a suspended child could resurrect an in-place popup, or
/// dedup could swallow a reopen, the next time its parent's popup opens
/// again.
pub(super) fn teardown_floating(
    state: &mut WaylandState,
    kind: &FloatingKind,
    cause: TeardownCause,
) {
    let links: Vec<(FloatingKind, Option<FloatingKind>)> = state
        .floating_surfaces
        .iter()
        .map(|(surface_kind, floating)| (surface_kind.clone(), floating.parent.clone()))
        .collect();
    let mut order = descendants_deepest_first(kind, &links);
    order.push(kind.clone());

    let Some(last) = order.len().checked_sub(1) else {
        return;
    };
    for (index, surface_kind) in order.iter().enumerate() {
        state.pending_children.remove(surface_kind);
        let Some(floating) = state.floating_surfaces.remove(surface_kind) else {
            continue;
        };
        leave_dying_surface(state, &floating);
        state.surface_to_id.remove(&floating.surface);
        state.keyboard.forget_focus(&floating.surface);
        for child in floating.children.surfaces() {
            state.surface_to_id.remove(child);
        }
        if index != last || cause != TeardownCause::OwnerClosed {
            notify_dismissed(state, surface_kind);
        }
    }
}

/// If the pointer is on `floating` — its owner's own area, a child
/// composited into it, or an old-style child subsurface — whatever it
/// targets lives on a surface about to be destroyed: that target gets its
/// `PointerLeave` now and any grab frozen onto it ends.
///
/// Keyed on `pointer_surface` rather than on the target's identity because
/// `pointer_target` is always routed from `pointer_surface` (only Enter and
/// Leave change the surface, and both end a grab), so this is exact even
/// if the same module also has a target elsewhere. A compositor Leave
/// arriving after this finds no target and sends nothing; one arriving
/// before already took it, leaving nothing here to send.
fn leave_dying_surface(state: &mut WaylandState, floating: &FloatingSurface) {
    let Some(surface) = state.pointer_surface.as_ref() else {
        return;
    };
    let on_floating =
        *surface == floating.surface || floating.children.surfaces().any(|child| child == surface);
    if !on_floating {
        return;
    }
    state.pointer_grab.cancel();
    if let Some(target) = state.pointer_target.take() {
        let surface = target.2;
        send(state, &target, PointerEvent::PointerLeave { surface });
    }
}

fn notify_dismissed(state: &WaylandState, kind: &FloatingKind) {
    let (target, event) = match kind {
        FloatingKind::Popup(target) => (target, SurfaceLifecycleEvent::PopupDismissed),
        FloatingKind::Panel(target) => (target, SurfaceLifecycleEvent::PanelDismissed),
        FloatingKind::Tooltip => return,
    };
    let message = (
        target.monitor_id().clone(),
        InteractionEvent::Lifecycle(event),
    );
    state.hub.pointer_router().send(target.module_id(), message);
}

/// Attaches the back slot at `bar_scale`, damages all of it and commits.
pub(super) fn commit_surface(floating: &mut FloatingSurface, bar_scale: i32) {
    let (w_i32, h_i32) = (
        to_i32(floating.size.width()),
        to_i32(floating.size.height()),
    );
    floating.surface.set_buffer_scale(bar_scale);
    floating
        .surface
        .attach(Some(floating.shm_buffer.current_buffer()), 0, 0);
    floating.surface.damage_buffer(0, 0, w_i32, h_i32);
    floating.surface.commit();
    floating.shm_buffer.swap_buffers();
}

pub(super) fn update_existing_floating(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    frame: FloatingFrame,
) -> Result<(), DisplayServerError> {
    let (size, bar_scale) = (*frame.buffer.size(), frame.placement.anchor.bar_scale);
    let Some(floating) = state.floating_surfaces.get_mut(&frame.kind) else {
        return Ok(());
    };
    floating.scale = bar_scale;

    if floating.size == size {
        floating.base = frame.buffer;
        repaint(floating, bar_scale);
        return Ok(());
    }

    let shm = bound_global(state.shm.as_ref(), "SHM")?;
    let source = ShmSource::new(shm, state.app_env.xdg_runtime_dir().as_path());
    let new_shm_buffer = allocate_buffer(source, size, queue_handle)?;
    let xdg_wm_base = bound_global(state.xdg_wm_base.as_ref(), "XDG WM Base")?;
    reposition(
        floating,
        &create_positioner(xdg_wm_base, queue_handle, &frame.placement),
    );
    // Blend into the new buffer, not the old one, before committing it.
    floating.shm_buffer = new_shm_buffer;
    floating.size = size;
    // Only now: `base` must keep the shm buffer's size if any step above fails.
    floating.base = frame.buffer;
    repaint(floating, bar_scale);
    Ok(())
}

/// Moves `floating`'s popup to `positioner`'s placement under a new token,
/// then destroys the positioner.
fn reposition(floating: &mut FloatingSurface, positioner: &XdgPositioner) {
    floating.reposition_token = floating.reposition_token.wrapping_add(1);
    floating
        .xdg_popup
        .reposition(positioner, floating.reposition_token);
    positioner.destroy();
}

#[cfg(test)]
mod floating_setup_tests {
    use super::*;
    use crate::adapters::wayland::floating_anchor::AnchorInfo;
    use crate::adapters::wayland::floating_surface::FloatingPlacement;
    use crate::adapters::wayland::popup_placement::PopupPlacement;
    use crate::adapters::wayland::state::WaylandState;
    use crate::adapters::wayland::tests::fixture::wire::{Request, id};
    use crate::adapters::wayland::tests::fixture::{Fake, lose_runtime_dir, popup_kind, solid};
    use cranky_config::domain::PopupEmbed;
    use cranky_events::core::PointerSerial;
    use cranky_events::core::SurfaceKind;
    use cranky_primitives::{ModuleId, MonitorId, PopupOffset};
    use cranky_render::layout_engine::domain::PopupTarget;

    /// `xdg_popup.grab`.
    const GRAB: u16 = 1;

    fn anchor(fake: &Fake) -> AnchorInfo {
        AnchorInfo {
            bar_scale: 1,
            parent_role: FloatingParentRole::Popup(fake.xdg_surface()),
            anchor_x: 0,
            anchor_y: 0,
            anchor_w: 1,
            anchor_h: 1,
            target_monitor_id: MonitorId::new("DP-1"),
            placement: PopupPlacement::top(),
        }
    }

    fn create(
        fake: &Fake,
        state: &mut WaylandState,
        parent: Option<FloatingKind>,
    ) -> Result<(), DisplayServerError> {
        let placement = FloatingPlacement {
            anchor: anchor(fake),
            text_w: 2,
            text_h: 1,
            offset: PopupOffset::default(),
        };
        let frame = FloatingFrame {
            kind: popup_kind(),
            parent,
            buffer: solid(2, 1, [1; 4]),
            placement,
        };
        create_new_floating(state, &fake.queue_handle, frame)
    }

    #[test]
    fn create_new_floating_without_shm_or_its_memory_fails() {
        let fake = Fake::new();
        let unbinds: [fn(&mut WaylandState); 2] = [|state| state.shm = None, lose_runtime_dir];
        for unbind in unbinds {
            let mut state = fake.state(PopupEmbed::Composite);
            unbind(&mut state);
            assert!(create(&fake, &mut state, None).is_err());
            assert!(state.floating_surfaces.is_empty());
        }
    }

    #[test]
    fn create_new_floating_records_its_parent() {
        let fake = Fake::new();
        let mut state = fake.state(PopupEmbed::Composite);
        let parent = FloatingKind::Tooltip;
        create(&fake, &mut state, Some(parent.clone())).expect("created");
        assert_eq!(state.floating_surfaces[&popup_kind()].parent, Some(parent));
    }

    #[test]
    fn new_popup_grabs_the_seat_with_the_last_button_serial() {
        let fake = Fake::new();
        let mut state = fake.state(PopupEmbed::Composite);
        let seat = fake.seat();
        state.seat = Some(seat.clone());
        state.last_button_serial = Some(PointerSerial::new(42));
        fake.requests();

        create(&fake, &mut state, None).expect("created");

        let popup = id(&state.floating_surfaces[&popup_kind()].xdg_popup);
        let grabs: Vec<[u32; 4]> = fake
            .requests()
            .into_iter()
            .filter(|request| request.object == popup && request.opcode == GRAB)
            .map(|request| request.args)
            .collect();
        assert_eq!(grabs, vec![[id(&seat), 42, 0, 0]]);
    }

    /// `zwlr_layer_surface_v1.get_popup` and `xdg_surface.get_popup`.
    const LAYER_GET_POPUP: u16 = 5;
    const XDG_GET_POPUP: u16 = 2;

    /// A frame of `kind` anchored to `parent_role`.
    fn frame_of(fake: &Fake, kind: FloatingKind, parent_role: FloatingParentRole) -> FloatingFrame {
        let placement = FloatingPlacement {
            anchor: AnchorInfo {
                parent_role,
                ..anchor(fake)
            },
            text_w: 2,
            text_h: 1,
            offset: PopupOffset::default(),
        };
        FloatingFrame {
            kind,
            parent: None,
            buffer: solid(2, 1, [1; 4]),
            placement,
        }
    }

    /// A new popup or panel routes pointer events to its owner on its
    /// monitor; a tooltip gets no routing.
    #[test]
    fn new_popup_and_panel_route_the_pointer_and_a_tooltip_does_not() {
        let fake = Fake::new();
        let target = PopupTarget::new(ModuleId::new(4), MonitorId::new("HDMI-A-1"));
        let kinds = [
            (
                FloatingKind::Popup(target.clone()),
                Some(SurfaceKind::Popup),
            ),
            (FloatingKind::Panel(target), Some(SurfaceKind::Panel)),
            (FloatingKind::Tooltip, None),
        ];
        for (kind, surface_kind) in kinds {
            let mut state = fake.state(PopupEmbed::Composite);
            let role = FloatingParentRole::Popup(fake.xdg_surface());
            let frame = frame_of(&fake, kind.clone(), role);
            create_new_floating(&mut state, &fake.queue_handle, frame).expect("created");
            let surface = &state.floating_surfaces[&kind].surface;
            let route = surface_kind
                .map(|surface_kind| (ModuleId::new(4), MonitorId::new("DP-1"), surface_kind));
            assert_eq!(state.surface_to_id.get(surface), route.as_ref());
        }
    }

    /// A popup on a bar is given to the bar's layer surface and has no xdg
    /// parent; a nested one names its parent's `xdg_surface` instead.
    #[test]
    fn new_popup_is_parented_to_the_layer_surface_or_its_parent() {
        let fake = Fake::new();
        let bar = fake.bar("DP-1", 1);
        let parent = fake.xdg_surface();
        let roles = [
            (FloatingParentRole::Layer(bar.layer_surface.clone()), (0, 1)),
            (FloatingParentRole::Popup(parent.clone()), (id(&parent), 0)),
        ];
        for (role, expected) in roles {
            let mut state = fake.state(PopupEmbed::Composite);
            fake.requests();
            let frame = frame_of(&fake, popup_kind(), role);
            create_new_floating(&mut state, &fake.queue_handle, frame).expect("created");
            let xdg_popup = id(&state.floating_surfaces[&popup_kind()].xdg_popup);
            let parents = popup_parents(&fake.requests(), id(&bar.layer_surface), xdg_popup);
            assert_eq!(parents, expected);
        }
    }

    /// The parent `xdg_popup` names in its `xdg_surface.get_popup` (0 for
    /// none), and how many times `layer_surface` was given it.
    fn popup_parents(requests: &[Request], layer_surface: u32, xdg_popup: u32) -> (u32, usize) {
        let get_popup = requests
            .iter()
            .find(|request| request.opcode == XDG_GET_POPUP && request.arg == xdg_popup)
            .expect("xdg_surface.get_popup");
        let to_layer = requests
            .iter()
            .filter(|request| request.object == layer_surface)
            .filter(|request| request.opcode == LAYER_GET_POPUP && request.arg == xdg_popup)
            .count();
        (get_popup.args[1], to_layer)
    }
}

#[cfg(test)]
mod floating_teardown_tests {
    use super::*;
    use crate::adapters::wayland::dispatch_pointer::{handle_pointer_button, record_button_serial};
    use crate::adapters::wayland::dispatch_pointer::{
        handle_pointer_enter, handle_pointer_leave, handle_pointer_motion,
    };
    use crate::adapters::wayland::floating_surface::hide_floating;
    use crate::adapters::wayland::tests::fixture::pointer::{
        CHILD, Event, LEFT, OWNER, PRESSED, bar, bar_module, child, drain, enter, leave, owner,
        popup,
    };
    use crate::adapters::wayland::tests::fixture::{Fake, popup_kind, solid};
    use crate::composite::CompositeLayers;
    use cranky_config::domain::PopupEmbed;
    use cranky_events::core::SurfaceKind;
    use cranky_primitives::render::{ModuleFrame, PlacedBuffer};
    use cranky_primitives::{ModuleId, MonitorId, Position, Size};
    use cranky_render::layout_engine::domain::PopupTarget;

    fn dismissed() -> Event {
        let event = InteractionEvent::Lifecycle(SurfaceLifecycleEvent::PopupDismissed);
        (ModuleId::new(OWNER), MonitorId::new("DP-1"), event)
    }

    fn pending_layer() -> CompositeLayers {
        let mut layers = CompositeLayers::default();
        let (id, monitor) = (ModuleId::new(CHILD), MonitorId::new("DP-1"));
        layers.upsert(ModuleFrame::new(
            id,
            monitor,
            PlacedBuffer::new(Position::new(0, 0), solid(1, 1, [1; 4])),
        ));
        layers
    }

    /// Teardown first, the compositor's Leave for the dead surface after.
    #[test]
    fn teardown_clears_pointer_target_and_sends_leave() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (11.0, 3.0));
        drain(&mut rx);
        teardown_floating(&mut state, &popup_kind(), TeardownCause::External);
        let expected = vec![child(leave(SurfaceKind::Bar)), dismissed()];
        assert_eq!(drain(&mut rx), expected);
        assert_eq!(state.pointer_target, None);
        handle_pointer_leave(&mut state);
        assert_eq!(drain(&mut rx), vec![]);
    }

    /// The compositor's Leave first, teardown after.
    #[test]
    fn teardown_after_compositor_leave_sends_no_second_leave() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (11.0, 3.0));
        drain(&mut rx);
        handle_pointer_leave(&mut state);
        teardown_floating(&mut state, &popup_kind(), TeardownCause::External);
        let expected = vec![child(leave(SurfaceKind::Bar)), dismissed()];
        assert_eq!(drain(&mut rx), expected);
    }

    /// Hyprland enters the surface underneath without a Leave for the dead
    /// one; the child already got its Leave, so it gets no second one.
    #[test]
    fn teardown_then_enter_elsewhere_sends_no_stale_leave() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let bar_surface = bar_module(&fake, &mut state);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (11.0, 3.0));
        drain(&mut rx);
        hide_floating(&mut state, &popup_kind());
        assert_eq!(drain(&mut rx), vec![child(leave(SurfaceKind::Bar))]);
        handle_pointer_enter(&mut state, &bar_surface, (4.0, 4.0));
        assert_eq!(drain(&mut rx), vec![bar(enter(SurfaceKind::Bar))]);
    }

    #[test]
    fn teardown_cancels_grab_frozen_on_torn_down_child() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (11.0, 3.0));
        record_button_serial(&mut state, 7);
        handle_pointer_button(&mut state, LEFT, PRESSED);
        drain(&mut rx);
        hide_floating(&mut state, &popup_kind());
        assert_eq!(drain(&mut rx), vec![child(leave(SurfaceKind::Bar))]);
        assert!(!state.pointer_grab.is_active());
        handle_pointer_motion(&mut state, (12.0, 3.0));
        assert_eq!(drain(&mut rx), vec![]);
    }

    #[test]
    fn teardown_while_hovering_owner_area_leaves_owner() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (1.0, 1.0));
        drain(&mut rx);
        hide_floating(&mut state, &popup_kind());
        assert_eq!(drain(&mut rx), vec![owner(leave(SurfaceKind::Popup))]);
        assert_eq!(state.pointer_target, None);
    }

    #[test]
    fn teardown_keeps_pointer_target_on_other_surface() {
        let fake = Fake::new();
        let (mut state, _) = popup(&fake, 1);
        let bar_surface = bar_module(&fake, &mut state);
        handle_pointer_enter(&mut state, &bar_surface, (4.0, 4.0));
        let before = state.pointer_target.clone();
        let mut rx = state.hub.pointer_router().tap();
        hide_floating(&mut state, &popup_kind());
        assert_eq!(drain(&mut rx), vec![]);
        assert!(before.is_some());
        assert_eq!(state.pointer_target, before);
    }

    /// The owner closed its own popup: it gets no notice, but a nested
    /// popup's owner still does.
    #[test]
    fn teardown_by_owner_notifies_only_descendants() {
        let fake = Fake::new();
        let (mut state, _) = popup(&fake, 1);
        let nested = FloatingKind::Popup(PopupTarget::new(
            ModuleId::new(CHILD),
            MonitorId::new("DP-1"),
        ));
        let mut floating = fake.floating(Size::new(1, 1), solid(1, 1, [0; 4]));
        floating.parent = Some(popup_kind());
        state.floating_surfaces.insert(nested, floating);
        let mut rx = state.hub.pointer_router().tap();
        teardown_floating(&mut state, &popup_kind(), TeardownCause::OwnerClosed);
        let event = InteractionEvent::Lifecycle(SurfaceLifecycleEvent::PopupDismissed);
        let expected = vec![(ModuleId::new(CHILD), MonitorId::new("DP-1"), event)];
        assert_eq!(drain(&mut rx), expected);
        assert!(state.floating_surfaces.is_empty());
    }

    #[test]
    fn teardown_unregisters_child_subsurfaces() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let module_surface = fake.module_surface(&surface);
        let child_surface = module_surface.surface.clone();
        let route = (
            ModuleId::new(CHILD),
            MonitorId::new("DP-1"),
            SurfaceKind::Popup,
        );
        state.surface_to_id.insert(child_surface.clone(), route);
        let floating = state
            .floating_surfaces
            .get_mut(&popup_kind())
            .expect("popup");
        floating.children = Children::new(PopupEmbed::Subsurface);
        floating
            .children
            .surfaces_map_mut()
            .insert(ModuleId::new(CHILD), module_surface);
        teardown_floating(&mut state, &popup_kind(), TeardownCause::External);
        assert!(!state.surface_to_id.contains_key(&child_surface));
        assert!(!state.surface_to_id.contains_key(&surface));
    }

    #[test]
    fn teardown_and_hide_discard_pending_children() {
        let fake = Fake::new();
        // Hidden before it was ever shown: only its pending children exist.
        let mut state = fake.state(PopupEmbed::Composite);
        state.pending_children.insert(popup_kind(), pending_layer());
        hide_floating(&mut state, &popup_kind());
        assert!(state.pending_children.is_empty());

        // Torn down with a nested popup: both kinds' pending children go.
        let (mut state, _) = popup(&fake, 1);
        let nested = FloatingKind::Popup(PopupTarget::new(
            ModuleId::new(CHILD),
            MonitorId::new("DP-1"),
        ));
        let mut floating = fake.floating(Size::new(1, 1), solid(1, 1, [0; 4]));
        floating.parent = Some(popup_kind());
        state.floating_surfaces.insert(nested.clone(), floating);
        state.pending_children.insert(popup_kind(), pending_layer());
        state.pending_children.insert(nested, pending_layer());
        teardown_floating(&mut state, &popup_kind(), TeardownCause::External);
        assert!(state.pending_children.is_empty());
    }
}

#[cfg(test)]
mod floating_update_tests {
    use super::*;
    use crate::adapters::wayland::floating_anchor::{AnchorInfo, FloatingParentRole};
    use crate::adapters::wayland::floating_surface::FloatingPlacement;
    use crate::adapters::wayland::popup_placement::PopupPlacement;
    use crate::adapters::wayland::tests::fixture::wire::damage_of;
    use crate::adapters::wayland::tests::fixture::{Fake, lose_runtime_dir, popup_kind, solid};
    use cranky_config::domain::PopupEmbed;
    use cranky_primitives::geometry::Size;
    use cranky_primitives::{ModuleId, MonitorId, PopupOffset};
    use cranky_render::layout_engine::domain::FloatingKind;
    use cranky_render::layout_engine::domain::PopupTarget;

    /// Shows a 2×1 frame as `kind` over whatever `state` holds.
    fn update(
        fake: &Fake,
        state: &mut WaylandState,
        kind: &FloatingKind,
    ) -> Result<(), DisplayServerError> {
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
        let frame = FloatingFrame {
            kind: kind.clone(),
            parent: None,
            buffer: solid(2, 1, [1; 4]),
            placement,
        };
        update_existing_floating(state, &fake.queue_handle, frame)
    }

    #[test]
    fn update_of_a_surface_not_shown_does_nothing() {
        let fake = Fake::new();
        let mut state = fake.state(PopupEmbed::Composite);
        let other = FloatingKind::Panel(PopupTarget::new(ModuleId::new(5), MonitorId::new("DP-1")));
        update(&fake, &mut state, &other).expect("ignored");
        assert!(state.floating_surfaces.is_empty());
    }

    #[test]
    fn failed_resize_keeps_the_old_buffer() {
        let fake = Fake::new();
        let unbinds: [fn(&mut WaylandState); 2] = [lose_runtime_dir, |state| {
            state.xdg_wm_base = None;
        }];
        for unbind in unbinds {
            let mut state = fake.state(PopupEmbed::Composite);
            let floating = fake.floating(Size::new(1, 1), solid(1, 1, [0; 4]));
            state.floating_surfaces.insert(popup_kind(), floating);
            unbind(&mut state);

            assert!(update(&fake, &mut state, &popup_kind()).is_err());

            let floating = &state.floating_surfaces[&popup_kind()];
            assert_eq!(floating.size, Size::new(1, 1));
            assert_eq!(*floating.base.size(), Size::new(1, 1));
        }
    }

    #[test]
    fn repaint_after_configure_damages_the_whole_surface() {
        let fake = Fake::new();
        let mut floating = fake.floating(Size::new(2, 1), solid(2, 1, [1; 4]));
        floating.configure.mark_configured();
        fake.requests();

        repaint(&mut floating, 1);

        let damage = damage_of(&fake.requests(), &floating.surface);
        assert_eq!(damage, vec![[0, 0, 2, 1]]);
    }

    #[test]
    fn resize_allocates_and_damages_the_new_size() {
        let fake = Fake::new();
        let mut state = fake.state(PopupEmbed::Composite);
        let mut floating = fake.floating(Size::new(1, 1), solid(1, 1, [0; 4]));
        floating.configure.mark_configured();
        state.floating_surfaces.insert(popup_kind(), floating);
        fake.requests();

        update(&fake, &mut state, &popup_kind()).expect("resized");

        let floating = &state.floating_surfaces[&popup_kind()];
        let shm_size = (floating.shm_buffer.width(), floating.shm_buffer.height());
        assert_eq!((floating.size, shm_size), (Size::new(2, 1), (2, 1)));
        let damage = damage_of(&fake.requests(), &floating.surface);
        assert_eq!(damage, vec![[0, 0, 2, 1]]);
    }
}
