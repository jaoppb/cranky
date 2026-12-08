//! The surfaces the Wayland state keeps per output: bars, module subsurfaces and floating popups.
use super::bar_geometry::BarGeometry;
use super::bar_transition::BarSlide;
use super::command::SurfaceCommand;
use super::floating_anchor::ChildPlacement;
use crate::adapters::shm::ShmBuffer;
use crate::composite::CompositeLayers;
use cranky_config::domain::{BarLayer, Visibility};
use cranky_primitives::geometry::{Position, Size};
use cranky_primitives::render::RenderBuffer;
use cranky_primitives::{BarName, ModuleId};
use std::collections::HashMap;
use wayland_client::protocol::{
    wl_output::WlOutput, wl_subsurface::WlSubsurface, wl_surface::WlSurface,
};
use wayland_protocols::xdg::shell::client::{xdg_popup::XdgPopup, xdg_surface::XdgSurface};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1;

pub(crate) struct FloatingSurface {
    pub(crate) surface: WlSurface,
    pub(crate) xdg_surface: XdgSurface,
    pub(crate) xdg_popup: XdgPopup,
    pub(crate) shm_buffer: ShmBuffer,
    pub(crate) size: Size,
    pub(crate) reposition_token: u32,
    /// Modules embedded inside this floating surface's own content (gap 4)
    /// — each gets its own subsurface, parented here instead of to
    /// `bar.surface`. Dropped automatically (destroying every child
    /// subsurface) whenever this `FloatingSurface` itself is dropped, since
    /// field drop order runs after this type's own `Drop::drop` body.
    pub(crate) module_surfaces: HashMap<ModuleId, ModuleSurface>,
    /// The floating surface this one is nested inside (decision 7), fixed
    /// at creation — `None` for one owned by a module embedded directly in
    /// the bar tree. Read back as the parent link when walking ancestor or
    /// descendant chains for exclusivity and teardown ordering.
    pub(crate) parent: Option<cranky_render::layout_engine::domain::FloatingKind>,
    /// The owner's last rendered frame, kept so a child update can re-blend
    /// without the owner re-rendering.
    pub(crate) base: RenderBuffer,
    /// Embedded children's pixels, blended over `base` (composite mode).
    pub(crate) layers: CompositeLayers,
    /// Whether the first `xdg_surface.configure` arrived; until then nothing
    /// may be attached or committed.
    pub(crate) configure: ConfigureGate,
    /// Buffer scale the surface was last placed with (its anchor's bar scale).
    pub(crate) scale: i32,
}

/// Tracks a surface's first configure event (`xdg_surface.configure` for a
/// floating surface, the layer surface's `configure` for a bar): until it
/// arrives nothing may be attached or committed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConfigureGate {
    /// No configure event yet.
    #[default]
    Pending,
    /// The first configure event arrived.
    Configured,
}

impl ConfigureGate {
    pub(crate) const fn is_configured(self) -> bool {
        matches!(self, Self::Configured)
    }

    pub(crate) const fn mark_configured(&mut self) {
        *self = Self::Configured;
    }
}

impl Drop for FloatingSurface {
    fn drop(&mut self) {
        self.xdg_popup.destroy();
        self.xdg_surface.destroy();
        self.surface.destroy();
    }
}

pub(crate) struct WaylandOutputInfo {
    pub(crate) global_id: u32,
    pub(crate) output: WlOutput,
    pub(crate) name: String,
    pub(crate) scale: i32,
}

pub(crate) struct WaylandBar {
    /// The bar this surface belongs to; with `output_name` it addresses the surface.
    pub(crate) bar_name: BarName,
    pub(crate) output_name: String,
    pub(crate) surface: WlSurface,
    pub(crate) layer_surface: ZwlrLayerSurfaceV1,
    pub(crate) shm_buffer: ShmBuffer,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(super) geometry: BarGeometry,
    /// The layer the surface is on now, which a rule can change.
    pub(super) layer: BarLayer,
    /// The rules last left out of this bar for breaking a cross-key rule, so each is reported once.
    pub(super) skipped_rules: Vec<usize>,
    pub(crate) scale: i32,
    pub(crate) module_surfaces: HashMap<ModuleId, ModuleSurface>,
    pub(crate) configure: ConfigureGate,
    /// Whether the bar is mapped; a hidden bar keeps its layer surface, unmapped.
    pub(crate) visibility: Visibility,
    /// The newest frame each of the bar's modules painted while the bar could not take it
    /// (hidden, or waiting for a configure), attached when it can.
    pub(crate) held: HashMap<ModuleId, SurfaceCommand>,
    /// What the next configure puts on the surface before the held frames.
    pub(crate) resume: Resume,
    /// The slide the bar is making, if it is making one.
    pub(super) slide: Option<BarSlide>,
}

/// What a bar shows again when it is configured after being hidden.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resume {
    /// Nothing: the bar has never been hidden, or it already showed again.
    #[default]
    Nothing,
    /// The frame attached before it was hidden, which nothing repaints for.
    LastFrame,
}

pub(crate) struct ModuleSurface {
    pub(crate) surface: WlSurface,
    pub(crate) subsurface: WlSubsurface,
    pub(crate) shm_buffer: ShmBuffer,
    pub(crate) size: Size,
    pub(crate) x: i32,
    pub(crate) y: i32,
}

impl ModuleSurface {
    pub(super) const fn placement(&self) -> ChildPlacement {
        ChildPlacement::new(self.x, self.y, self.size)
    }

    /// Moves the subsurface to `position` on its parent, unless it is
    /// already there.
    pub(super) fn move_to(&mut self, position: Position) {
        if self.x != position.x() || self.y != position.y() {
            self.subsurface.set_position(position.x(), position.y());
            self.x = position.x();
            self.y = position.y();
        }
    }
}

impl FloatingSurface {
    /// Where `module_id` is embedded in this surface: a composited layer
    /// first, else an old-style subsurface.
    pub(super) fn child_placement(&self, module_id: ModuleId) -> Option<ChildPlacement> {
        self.layers
            .get(module_id)
            .map(|layer| {
                ChildPlacement::new(
                    layer.position().x(),
                    layer.position().y(),
                    *layer.buffer().size(),
                )
            })
            .or_else(|| {
                self.module_surfaces
                    .get(&module_id)
                    .map(ModuleSurface::placement)
            })
    }
}

impl Drop for ModuleSurface {
    fn drop(&mut self) {
        self.subsurface.destroy();
        self.surface.destroy();
    }
}

impl Drop for WaylandBar {
    fn drop(&mut self) {
        self.module_surfaces.clear();
        self.layer_surface.destroy();
        self.surface.destroy();
    }
}
