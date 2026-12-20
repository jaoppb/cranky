//! The surfaces the Wayland state keeps per output: bars, module subsurfaces and floating popups.
use super::bar_backdrop::Backdrop;
use super::bar_fade::BarFade;
use super::bar_geometry::BarGeometry;
use super::bar_resize::ResizeBudget;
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
use std::ops::{Deref, DerefMut};
use wayland_client::protocol::{
    wl_output::WlOutput, wl_subsurface::WlSubsurface, wl_surface::WlSurface,
};
use wayland_protocols::wp::alpha_modifier::v1::client::wp_alpha_modifier_surface_v1::WpAlphaModifierSurfaceV1;
use wayland_protocols::wp::alpha_modifier::v1::client::wp_alpha_modifier_v1::WpAlphaModifierV1;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;
use wayland_protocols::xdg::shell::client::{xdg_popup::XdgPopup, xdg_surface::XdgSurface};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::ZxdgOutputManagerV1, zxdg_output_v1::ZxdgOutputV1,
};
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
    /// How large the output is, as far as the compositor has said.
    pub(crate) extent: OutputExtent,
    /// The object that reports the output's logical size, when the compositor has the manager.
    pub(crate) xdg_output: Option<ZxdgOutputV1>,
}

/// The outputs the compositor announced, the manager that reports their logical size when
/// it has one, and the global that stretches a surface over one. It stands for the list of outputs.
#[derive(Default)]
pub(crate) struct OutputList {
    infos: Vec<WaylandOutputInfo>,
    /// Absent on a compositor without `zxdg_output_manager_v1`.
    pub(crate) manager: Option<ZxdgOutputManagerV1>,
    /// Stretches a backdrop over its output; absent on a compositor without `wp_viewporter`.
    pub(crate) viewporter: Option<WpViewporter>,
    /// Fades a surface; absent on a compositor without `wp_alpha_modifier_v1`.
    pub(crate) alpha_modifier: Option<WpAlphaModifierV1>,
}

impl Deref for OutputList {
    type Target = Vec<WaylandOutputInfo>;

    fn deref(&self) -> &Self::Target {
        &self.infos
    }
}

impl DerefMut for OutputList {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.infos
    }
}

/// An output's size, from what the compositor reports: its logical size when
/// `zxdg_output_v1` gives one, else its current mode divided by its scale.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OutputExtent {
    logical: Option<Size>,
    mode: Option<Size>,
}

impl OutputExtent {
    /// Records the logical size `zxdg_output_v1` reported.
    pub(crate) const fn set_logical(&mut self, size: Size) {
        self.logical = Some(size);
    }

    /// Records the current mode, in physical pixels.
    pub(crate) const fn set_mode(&mut self, size: Size) {
        self.mode = Some(size);
    }

    /// The output's size in logical pixels at `scale`: the reported logical size, else the mode
    /// divided by the scale and rounded; `None` while the compositor has said neither.
    pub(crate) fn size(&self, scale: i32) -> Option<Size> {
        self.logical.or_else(|| {
            let mode = self.mode?;
            let divisor = u32::try_from(scale).ok().filter(|divisor| *divisor > 0)?;
            let half = divisor.checked_div(2)?;
            let width = mode.width().saturating_add(half).checked_div(divisor)?;
            let height = mode.height().saturating_add(half).checked_div(divisor)?;
            Some(Size::new(width, height))
        })
    }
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
    /// How many size changes in a row the bar has made, which bounds a resize loop.
    pub(super) budget: ResizeBudget,
    /// The size last asked of the compositor that its configure has not confirmed, a zero axis
    /// being one the compositor sizes; a newer resize replaces it.
    pub(super) pending_resize: Option<Size>,
    /// The surface that takes a press outside the bar; none when neither the bar nor a rule of it
    /// lists `click_outside`, or the compositor has no `wp_viewporter`.
    pub(super) backdrop: Option<Backdrop>,
    /// The bar's own alpha object and whether a dropped fade was reported.
    pub(super) fade: BarFade,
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
    /// The object that fades this surface with its bar; none until the bar first fades, and
    /// always none inside a popup or panel.
    pub(super) alpha: Option<WpAlphaModifierSurfaceV1>,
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
        self.release();
        self.subsurface.destroy();
        self.surface.destroy();
    }
}

impl Drop for WaylandBar {
    fn drop(&mut self) {
        self.module_surfaces.clear();
        self.fade.release();
        self.layer_surface.destroy();
        self.surface.destroy();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reported logical size wins over the mode, whatever the scale.
    #[test]
    fn logical_size_wins_over_the_mode() {
        let mut extent = OutputExtent::default();
        extent.set_mode(Size::new(3840, 2160));
        extent.set_logical(Size::new(2560, 1440));
        assert_eq!(extent.size(2), Some(Size::new(2560, 1440)));
    }

    /// Without a logical size the mode is divided by the scale, rounding to the nearest pixel.
    #[test]
    fn mode_divided_by_scale_is_the_fallback() {
        let mut extent = OutputExtent::default();
        assert_eq!(extent.size(1), None);
        extent.set_mode(Size::new(3840, 2161));
        assert_eq!(extent.size(2), Some(Size::new(1920, 1081)));
        assert_eq!(extent.size(1), Some(Size::new(3840, 2161)));
        assert_eq!(extent.size(0), None);
    }
}
