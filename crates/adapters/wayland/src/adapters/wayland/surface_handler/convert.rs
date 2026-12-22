//! Changing how a popup, panel or tooltip holds the modules embedded in it, in place: the other
//! form is built from the last frame each module submitted, so no module has to repaint, and the
//! surface is never unmapped.
use super::super::command::SurfaceCommand;
use super::super::floating_surface::repaint;
use super::super::state::WaylandState;
use super::handle_module_surface;
use crate::ports::DisplayServerError;
use cranky_config::domain::Paint;
use cranky_module_runtime::ports::SurfaceParent;
use cranky_primitives::render::ModuleFrame;
use cranky_render::layout_engine::domain::FloatingKind;
use tracing::warn;
use wayland_client::QueueHandle;

/// The form a surface is changed to, and the queue its new subsurfaces are made on.
pub(in super::super) struct Conversion<'queue> {
    form: Paint,
    queue_handle: &'queue QueueHandle<WaylandState>,
}

impl<'queue> Conversion<'queue> {
    /// A change to the form `form`.
    pub(in super::super) const fn new(
        form: Paint,
        queue_handle: &'queue QueueHandle<WaylandState>,
    ) -> Self {
        Self { form, queue_handle }
    }
}

/// Logs that a frame of a surface being converted could not be shown. Kept out of line to keep its
/// caller under `cognitive_complexity`.
fn log_conversion_failed(error: &DisplayServerError) {
    warn!("a surface changing how it holds its modules could not show a frame: {error}");
}

/// The form the popup config resolves for the floating surface `kind`: its bar's, for a popup or
/// panel, the global one for a tooltip.
pub(in super::super) fn floating_embed(state: &WaylandState, kind: &FloatingKind) -> Paint {
    match kind {
        FloatingKind::Popup(target) | FloatingKind::Panel(target) => state
            .popup_config_for(target.bar(), target.monitor_id())
            .paint(),
        FloatingKind::Tooltip => state.hub.config_rx().borrow().popup().paint(),
    }
}

impl WaylandState {
    /// Shows the frame of `cmd` on a subsurface of its parent.
    fn show_as_subsurface(&mut self, cmd: &SurfaceCommand, queue_handle: &QueueHandle<Self>) {
        if let Err(error) = handle_module_surface(self, queue_handle, cmd) {
            log_conversion_failed(&error);
        }
    }
}

/// Changes how the popup, panel or tooltip `kind` holds the modules embedded in it, the surface
/// staying as it is.
pub(in super::super) fn convert_floating(
    state: &mut WaylandState,
    kind: &FloatingKind,
    conversion: &Conversion<'_>,
) {
    let Some(floating) = state.floating_surfaces.get_mut(kind) else {
        return;
    };
    let frames = floating.children.frames();
    let subsurfaces = floating.children.take_subsurfaces();
    floating.children = super::super::children::Children::new(conversion.form);
    let scale = floating.scale;
    if conversion.form == Paint::Composite {
        for frame in &frames {
            floating.children.remember(frame.clone());
        }
    }
    repaint(floating, scale);
    for module_surface in subsurfaces {
        state.surface_to_id.remove(&module_surface.surface);
    }
    if conversion.form == Paint::Subsurface {
        show_subsurfaces(state, conversion.queue_handle, (kind, frames));
    }
}

/// Shows each of `frames` on a subsurface of the floating surface `kind`.
pub(in super::super) fn show_subsurfaces(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    (kind, frames): (&FloatingKind, Vec<ModuleFrame>),
) {
    for frame in frames {
        let cmd = SurfaceCommand::new(frame, Some(SurfaceParent::Floating(kind.clone())));
        state.show_as_subsurface(&cmd, queue_handle);
    }
}
