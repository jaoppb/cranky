//! Changing how a surface holds the modules embedded in it, in place: the other form is built from
//! the last frame each module submitted, so no module has to repaint, and the surface is never
//! unmapped.
use super::super::command::SurfaceCommand;
use super::super::floating_surface::repaint;
use super::super::focus::monitor_focus;
use super::super::state::WaylandState;
use super::bar_paint::commit_blend;
use super::{handle_bar_surface, handle_module_surface};
use crate::blend::Area;
use crate::domain::AppReadModel;
use crate::ports::DisplayServerError;
use cranky_config::domain::{PopupEmbed, Visibility};
use cranky_module_runtime::ports::SurfaceParent;
use cranky_primitives::render::ModuleFrame;
use cranky_render::layout_engine::domain::FloatingKind;
use tracing::warn;
use wayland_client::QueueHandle;

/// The form a surface is changed to, and the queue its new subsurfaces are made on.
pub(in super::super) struct Conversion<'queue> {
    form: PopupEmbed,
    queue_handle: &'queue QueueHandle<WaylandState>,
}

impl<'queue> Conversion<'queue> {
    /// A change to the form `form`.
    pub(in super::super) const fn new(
        form: PopupEmbed,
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
pub(in super::super) fn floating_embed(state: &WaylandState, kind: &FloatingKind) -> PopupEmbed {
    match kind {
        FloatingKind::Popup(target) | FloatingKind::Panel(target) => state
            .popup_config_for(target.bar(), target.monitor_id())
            .embed(),
        FloatingKind::Tooltip => state.hub.config_rx().borrow().popup().embed(),
    }
}

impl WaylandState {
    /// Brings every configured, shown bar to the `paint` its config resolves on its output now, and
    /// drops the children of the modules `read_model` no longer lists.
    pub(in super::super) fn paint_bars(
        &mut self,
        queue_handle: &QueueHandle<Self>,
        read_model: &AppReadModel,
    ) {
        let wanted: Vec<(usize, PopupEmbed)> = (0..self.bars.len())
            .filter_map(|index| Some((index, self.paint_wanted(index, read_model)?)))
            .collect();
        for (index, paint) in wanted {
            self.convert_bar(index, &Conversion::new(paint, queue_handle));
        }
        self.prune_stale_children(read_model.module_ids());
    }

    /// The `paint` the bar at `index` should be converted to, when it is configured and mapped (shown,
    /// or still in a transition that hides it) and its config resolves another than the one it has.
    fn paint_wanted(&self, index: usize, read_model: &AppReadModel) -> Option<PopupEmbed> {
        let bar = self.bars.get(index)?;
        let mapped = bar.visibility == Visibility::Shown || bar.slide.is_some();
        if !bar.configure.is_configured() || !mapped {
            return None;
        }
        let config = read_model.config().bars().get(&bar.bar_name)?;
        let focus = monitor_focus(&self.hub, &bar.output_name);
        let paint = config.resolve(&bar.output_name, focus).bar().paint();
        (paint != bar.canvas.children.embed()).then_some(paint)
    }

    /// Changes how the bar at `index` paints its modules: the layer surface is never unmapped, the
    /// pointer routes follow and a fade under way keeps its multiplier.
    fn convert_bar(&mut self, index: usize, conversion: &Conversion<'_>) {
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        let frames = bar.canvas.children.frames();
        let subsurfaces = bar.canvas.children.take_subsurfaces();
        let root = bar.canvas.root().cloned();
        bar.canvas.change_paint(conversion.form);
        for module_surface in subsurfaces {
            self.surface_to_id.remove(&module_surface.surface);
        }
        match conversion.form {
            PopupEmbed::Composite => self.compose_held(index, frames),
            PopupEmbed::Subsurface => self.split_held((root, frames), conversion),
        }
    }

    /// Makes `frames` the layers of the composite bar at `index` and commits the whole blend once.
    fn compose_held(&mut self, index: usize, frames: Vec<ModuleFrame>) {
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        for frame in frames {
            bar.canvas.children.remember(frame);
        }
        let whole = bar
            .canvas
            .root()
            .map(|root| Area::of_size(*root.buffer().size()));
        if let Some(whole) = whole {
            commit_blend(bar, whole);
        }
    }

    /// Puts the root's own frame alone on its layer surface, when it has painted, and one
    /// subsurface per frame of `frames` over it.
    fn split_held(
        &mut self,
        (root, frames): (Option<ModuleFrame>, Vec<ModuleFrame>),
        conversion: &Conversion<'_>,
    ) {
        if let Some(root) = root
            && let Err(error) = handle_bar_surface(
                self,
                conversion.queue_handle,
                &SurfaceCommand::new(root, None),
            )
        {
            log_conversion_failed(&error);
        }
        for frame in frames {
            let cmd = SurfaceCommand::new(frame, Some(SurfaceParent::Bar));
            self.show_as_subsurface(&cmd, conversion.queue_handle);
        }
    }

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
    if conversion.form == PopupEmbed::Composite {
        for frame in &frames {
            floating.children.remember(frame.clone());
        }
    }
    repaint(floating, scale);
    for module_surface in subsurfaces {
        state.surface_to_id.remove(&module_surface.surface);
    }
    if conversion.form == PopupEmbed::Subsurface {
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
