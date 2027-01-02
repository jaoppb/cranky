//! One module frame on its own subsurface: what showing it takes, the creating, resizing, moving
//! and committing of that subsurface, and where it goes: its parent surface and that parent's
//! module surfaces.
use super::super::bar_fade::AlphaSource;
use super::super::command::SurfaceCommand;
use super::super::input_region::{BarInput, InputShape, is_click_through, set_empty_input_region};
use super::super::state::{WaylandState, allocate_buffer};
use super::super::types::ModuleSurface;
use super::{attach_and_commit, bar_index, copy_surface_data};
use crate::adapters::shm::{ShmBuffer, ShmSource};
use crate::composite::PointerTarget;
use crate::ports::DisplayServerError;
use cranky_events::core::SurfaceKind;
use cranky_module_runtime::ports::SurfaceParent;
use cranky_primitives::ModuleId;
use cranky_primitives::geometry::Size;
use cranky_render::layout_engine::domain::FloatingKind;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::path::PathBuf;
use wayland_client::QueueHandle;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_shm::WlShm;
use wayland_client::protocol::wl_subcompositor::WlSubcompositor;
use wayland_client::protocol::wl_subsurface::WlSubsurface;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::wp::alpha_modifier::v1::client::wp_alpha_modifier_v1::WpAlphaModifierV1;

/// One module frame for a subsurface, with what showing it takes: its
/// parent, its bar and that bar's scale, the globals and the queue.
pub(super) struct SubsurfaceFrame<'a> {
    cmd: &'a SurfaceCommand,
    parent: &'a SurfaceParent,
    bar_index: usize,
    bar_scale: i32,
    compositor: WlCompositor,
    subcompositor: WlSubcompositor,
    shm: WlShm,
    xdg_runtime_dir: PathBuf,
    queue_handle: &'a QueueHandle<WaylandState>,
    /// The multiplier a fading bar has, with what makes the module's alpha object.
    dim: Option<(u32, WpAlphaModifierV1)>,
    /// The bar's `input`, for a module of the bar itself; a popup or panel keeps its own rule.
    input: Option<BarInput>,
}

impl<'a> SubsurfaceFrame<'a> {
    /// `cmd` bound to what showing it takes, or `None` while it has no
    /// parent, its monitor no bar, or `wl_shm` is not bound.
    pub(super) fn for_command(
        state: &WaylandState,
        queue_handle: &'a QueueHandle<WaylandState>,
        cmd: &'a SurfaceCommand,
    ) -> Result<Option<Self>, DisplayServerError> {
        // handle_cmd routes a frame here only with a parent, once wl_shm is bound and its monitor
        // has a bar.
        let (Some(parent), Some(bar_index), Some(shm)) =
            (cmd.parent(), bar_index(state, cmd), state.shm.clone())
        else {
            return Ok(None);
        };
        let Some(bar_scale) = state.bars.get(bar_index).map(|bar| bar.scale) else {
            return Ok(None);
        };
        let compositor = owned_global(state.compositor.as_ref(), "Compositor")?;
        let subcompositor = owned_global(state.subcompositor.as_ref(), "Subcompositor")?;
        let xdg_runtime_dir = state.app_env.xdg_runtime_dir().as_path().clone();
        let dim = state.dimming(bar_index, parent);
        Ok(Some(Self {
            cmd,
            parent,
            bar_index,
            bar_scale,
            compositor,
            subcompositor,
            shm,
            xdg_runtime_dir,
            queue_handle,
            dim,
            input: state.input_for(bar_index, parent),
        }))
    }

    const fn size(&self) -> Size {
        *self.cmd.buffer().size()
    }

    /// The pointer route to the frame's module, as a surface of `kind`.
    pub(super) fn route(&self, kind: SurfaceKind) -> PointerTarget {
        (self.cmd.module_id(), self.cmd.monitor_id().clone(), kind)
    }

    /// A buffer of the frame's size.
    fn buffer(&self) -> Result<ShmBuffer, DisplayServerError> {
        let source = ShmSource::new(&self.shm, &self.xdg_runtime_dir);
        allocate_buffer(source, self.size(), self.queue_handle)
    }

    /// The frame's module surface in its parent, first created under
    /// `parent_surface` when the parent has none; `None` while the parent
    /// does not exist.
    pub(super) fn module_surface<'s>(
        &self,
        state: &'s mut WaylandState,
        parent_surface: &WlSurface,
    ) -> Result<Option<&'s mut ModuleSurface>, DisplayServerError> {
        let Some(module_surfaces) = self.module_surfaces_mut(state) else {
            return Ok(None);
        };
        let module_surface = match module_surfaces.entry(self.cmd.module_id()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(self.create_module_surface(parent_surface)?),
        };
        Ok(Some(module_surface))
    }

    /// A desynchronized subsurface at the bar's scale under
    /// `parent_surface`, click-through inside a tooltip, with a buffer of the
    /// frame's size, at the parent's origin.
    fn create_module_surface(
        &self,
        parent_surface: &WlSurface,
    ) -> Result<ModuleSurface, DisplayServerError> {
        let surface = self.compositor.create_surface(self.queue_handle, ());
        surface.set_buffer_scale(self.bar_scale);
        let subsurface =
            self.subcompositor
                .get_subsurface(&surface, parent_surface, self.queue_handle, ());
        subsurface.set_desync();
        if matches!(self.parent, SurfaceParent::Floating(kind) if is_click_through(kind)) {
            set_empty_input_region(&self.compositor, &surface, self.queue_handle);
        }
        let shm_buffer = self.buffer()?;
        Ok(ModuleSurface {
            surface,
            subsurface,
            shm_buffer,
            size: self.size(),
            x: 0,
            y: 0,
            alpha: None,
            input_sent: InputShape::default(),
        })
    }

    /// Shows the frame on `module_surface`, resized and moved to it, then
    /// commits `parent_surface`.
    pub(super) fn present(
        &self,
        module_surface: &mut ModuleSurface,
        parent_surface: &WlSurface,
    ) -> Result<(), DisplayServerError> {
        self.attach(module_surface)?;
        parent_surface.commit();
        Ok(())
    }

    /// Commits the frame on `module_surface` synchronized to its parent, whose next commit shows
    /// it; the subsurface is returned to be desynchronized after that commit.
    pub(super) fn cache(
        &self,
        module_surface: &mut ModuleSurface,
    ) -> Result<WlSubsurface, DisplayServerError> {
        module_surface.subsurface.set_sync();
        self.attach(module_surface)?;
        Ok(module_surface.subsurface.clone())
    }

    /// Puts the frame on `module_surface`, resized and moved to it, and commits that surface.
    fn attach(&self, module_surface: &mut ModuleSurface) -> Result<(), DisplayServerError> {
        if module_surface.size != self.size() {
            module_surface.shm_buffer = self.buffer()?;
            module_surface.size = self.size();
        }
        module_surface.move_to(self.cmd.position());
        if let Some((factor, manager)) = &self.dim {
            module_surface.dim(*factor, &AlphaSource::new(manager, self.queue_handle));
        }
        copy_surface_data(&mut module_surface.shm_buffer, self.cmd.buffer().data());
        if let Some(input) = &self.input {
            module_surface.follow_input(input, (self.cmd.buffer(), self.bar_scale));
        }
        attach_and_commit(
            &module_surface.surface,
            &module_surface.shm_buffer,
            self.bar_scale,
        );
        module_surface.shm_buffer.swap_buffers();
        Ok(())
    }
}

impl WaylandState {
    /// The `input` a subsurface under `parent` follows: the bar's at `bar_index` for one of its
    /// own modules; a popup or panel keeps its own rule.
    fn input_for(&self, bar_index: usize, parent: &SurfaceParent) -> Option<BarInput> {
        let bar = self.bars.get(bar_index)?;
        matches!(parent, SurfaceParent::Bar).then(|| bar.canvas.input.clone())
    }
}

/// A clone of `global`, or the internal error naming it as not bound.
fn owned_global<T: Clone>(global: Option<&T>, name: &str) -> Result<T, DisplayServerError> {
    global
        .cloned()
        .ok_or_else(|| DisplayServerError::Internal(format!("{name} not bound")))
}

impl SubsurfaceFrame<'_> {
    /// The module surfaces of the frame's parent: its bar's, or the floating
    /// surface's it is embedded in; `None` while that surface does not exist.
    pub(super) fn module_surfaces_mut<'s>(
        &self,
        state: &'s mut WaylandState,
    ) -> Option<&'s mut HashMap<ModuleId, ModuleSurface>> {
        match self.parent {
            SurfaceParent::Bar => state
                .bars
                .get_mut(self.bar_index)
                .and_then(|bar| bar.canvas.children.subsurfaces_mut()),
            SurfaceParent::Floating(kind) => state
                .floating_surfaces
                .get_mut(kind)
                .and_then(|floating| floating.children.subsurfaces_mut()),
        }
    }

    /// Records the frame as its module's last on the children of its parent.
    pub(super) fn remember(&self, state: &mut WaylandState) {
        let children = match self.parent {
            SurfaceParent::Bar => state
                .bars
                .get_mut(self.bar_index)
                .map(|bar| &mut bar.canvas.children),
            SurfaceParent::Floating(kind) => state
                .floating_surfaces
                .get_mut(kind)
                .map(|floating| &mut floating.children),
        };
        if let Some(children) = children {
            children.remember(self.cmd.frame().clone());
        }
    }

    /// The surface the frame's subsurface should be parented to, plus the
    /// `SurfaceKind` to record for it in `surface_to_id` — `None` for a
    /// tooltip child, which (like the tooltip's own surface in
    /// `setup_new_floating`) gets no pointer routing today. `None` overall
    /// means the parent isn't ready yet (a popup not yet shown, or already
    /// torn down).
    ///
    /// The kind is always `SurfaceKind::Bar` when present: it names which of
    /// the *child's* trees to hit-test, and a child's own subsurface always
    /// shows its main tree, whatever it happens to be parented to. Recording
    /// the parent's kind instead would hit-test the child's own (empty) popup
    /// tree, so clicks inside an embedded module would never land.
    pub(super) fn parent_surface(
        &self,
        state: &WaylandState,
    ) -> Option<(WlSurface, Option<SurfaceKind>)> {
        match self.parent {
            SurfaceParent::Bar => state
                .bars
                .get(self.bar_index)
                .map(|bar| (bar.surface.clone(), Some(SurfaceKind::Bar))),
            SurfaceParent::Floating(kind) => {
                let surface_kind = match kind {
                    FloatingKind::Popup(_) | FloatingKind::Panel(_) => Some(SurfaceKind::Bar),
                    FloatingKind::Tooltip => None,
                };
                state
                    .floating_surfaces
                    .get(kind)
                    .map(|floating| (floating.surface.clone(), surface_kind))
            }
        }
    }
}
