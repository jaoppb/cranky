//! A bar painted into one buffer: the root's frame is the base, each module's frame a layer, and
//! the adapter blends them and commits the layer surface with only what changed. Also dropping the
//! modules that are gone.
use super::super::command::SurfaceCommand;
use super::super::state::{WaylandState, allocate_buffer};
use super::super::types::WaylandBar;
use super::bar_index;
use crate::adapters::shm::ShmSource;
use crate::blend::{Area, Plane, PlaneMut, copy_area};
use crate::ports::DisplayServerError;
use cranky_events::core::SurfaceKind;
use cranky_primitives::ModuleId;
use cranky_primitives::geometry::Size;
use cranky_primitives::render::ModuleFrame;
use tracing::{Level, span};
use wayland_client::QueueHandle;
use wayland_client::protocol::wl_surface::WlSurface;

/// The root module's frame, which sets the size of the bar's buffer, becomes the base of the
/// blend. A frame equal to the base is dropped: the root repaints on every pointer crossing,
/// usually with the same pixels.
pub(super) fn handle_composite_root(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    cmd: &SurfaceCommand,
) -> Result<(), DisplayServerError> {
    let (Some(shm), Some(bar)) = (
        state.shm.clone(),
        bar_index(state, cmd).and_then(|index| state.bars.get_mut(index)),
    ) else {
        return Ok(());
    };
    let size = *cmd.buffer().size();
    let source = ShmSource::new(&shm, state.app_env.xdg_runtime_dir().as_path());
    fit_buffer(bar, (source, size), queue_handle)?;
    if bar.canvas.shows_root(cmd.buffer()) {
        return Ok(());
    }
    bar.canvas.set_root(cmd.frame().clone());
    commit_blend(bar, Area::of_size(size));
    state.surface_to_id.insert(
        bar.surface.clone(),
        (cmd.module_id(), cmd.monitor_id().clone(), SurfaceKind::Bar),
    );
    Ok(())
}

/// Takes the frames `held` for the bar at `index` as one: its modules' layers and the root's
/// base, blended whole and committed once.
pub(super) fn commit_layers(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    (index, held): (usize, &[SurfaceCommand]),
) -> Result<(), DisplayServerError> {
    let (Some(shm), Some(bar)) = (state.shm.clone(), state.bars.get_mut(index)) else {
        return Ok(());
    };
    for child in held.iter().filter(|command| command.parent().is_some()) {
        bar.canvas.children.remember(child.frame().clone());
    }
    if let Some(root) = held.iter().find(|command| command.parent().is_none()) {
        let source = ShmSource::new(&shm, state.app_env.xdg_runtime_dir().as_path());
        fit_buffer(bar, (source, *root.buffer().size()), queue_handle)?;
        bar.canvas.set_root(root.frame().clone());
        state.surface_to_id.insert(
            bar.surface.clone(),
            (
                root.module_id(),
                root.monitor_id().clone(),
                SurfaceKind::Bar,
            ),
        );
    }
    let size = Size::new(bar.shm_buffer.width(), bar.shm_buffer.height());
    commit_blend(bar, Area::of_size(size));
    Ok(())
}

/// Gives `bar` a buffer of `size` when it has another, which makes both its slots new and its
/// blend stale.
fn fit_buffer(
    bar: &mut WaylandBar,
    (source, size): (ShmSource<'_>, Size),
    queue_handle: &QueueHandle<WaylandState>,
) -> Result<(), DisplayServerError> {
    if bar.shm_buffer.width() == size.width() && bar.shm_buffer.height() == size.height() {
        return Ok(());
    }
    bar.shm_buffer = allocate_buffer(source, size, queue_handle)?;
    bar.canvas.forget_blend();
    Ok(())
}

/// A module's frame becomes its layer of the bar's buffer; only what it covered and what it now
/// covers is rebuilt.
pub(super) fn handle_bar_layer(state: &mut WaylandState, cmd: &SurfaceCommand) {
    let Some(bar) = bar_index(state, cmd).and_then(|index| state.bars.get_mut(index)) else {
        return;
    };
    let module_id = cmd.module_id();
    let before = bar.canvas.layer_area(module_id, bar.scale);
    bar.canvas.children.remember(cmd.frame().clone());
    let after = bar.canvas.layer_area(module_id, bar.scale);
    commit_blend(bar, before.union(after));
}

/// Rebuilds `damage` of the bar's blend, copies what the shm slot being written lacks and commits
/// that much of the layer surface. Nothing is committed before the root has painted.
pub(super) fn commit_blend(bar: &mut WaylandBar, damage: Area) {
    let copy = {
        let _span = compose_span(bar, damage).entered();
        bar.canvas.rebuild(damage, bar.scale)
    };
    if copy.is_empty() {
        return;
    }
    let width = i64::from(bar.shm_buffer.width());
    let mut slot = PlaneMut::new(bar.shm_buffer.mmap_mut(), width);
    copy_area(&mut slot, Plane::new(bar.canvas.pixels(), width), copy);
    bar.surface.set_buffer_scale(bar.scale);
    bar.surface
        .attach(Some(bar.shm_buffer.current_buffer()), 0, 0);
    bar.surface.damage_buffer(
        pixel_i32(copy.x()),
        pixel_i32(copy.y()),
        pixel_i32(copy.width()),
        pixel_i32(copy.height()),
    );
    bar.canvas.follow_root_input(&bar.surface, bar.scale);
    bar.surface.commit();
    bar.shm_buffer.swap_buffers();
    bar.canvas.content.attached();
}

/// `value` as the `i32` of a Wayland request, saturating.
fn pixel_i32(value: i64) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// The trace-level span of one compose: the bar, its output and the rectangle damaged.
fn compose_span(bar: &WaylandBar, damage: Area) -> span::Span {
    span!(
        Level::TRACE,
        "compose_bar",
        bar = %bar.bar_name,
        output = %bar.output_name,
        x = damage.x(),
        y = damage.y(),
        width = damage.width(),
        height = damage.height(),
    )
}

impl WaylandState {
    /// Drops, from every bar, the children whose module `listed` no longer has: a layer is removed
    /// and its rectangle rebuilt, a subsurface is destroyed with its alpha object and its route.
    pub(in super::super) fn prune_stale_children(&mut self, listed: &[ModuleId]) {
        for index in 0..self.bars.len() {
            self.prune_bar(index, listed);
        }
    }

    /// [`WaylandState::prune_stale_children`] for the bar at `index`.
    fn prune_bar(&mut self, index: usize, listed: &[ModuleId]) {
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        let keep = |module_id: ModuleId| listed.contains(&module_id);
        let stale: Vec<ModuleId> = bar
            .canvas
            .children
            .frames()
            .iter()
            .map(ModuleFrame::module_id)
            .filter(|module_id| !keep(*module_id))
            .collect();
        let pruned = bar.canvas.children.prune(keep, bar.scale);
        bar.held.retain(|module_id, _| keep(*module_id));
        if !pruned.area().is_empty() {
            commit_blend(bar, pruned.area());
        }
        for surface in pruned.surfaces() {
            self.surface_to_id.remove(surface);
        }
        self.forget_pointer_on(&stale, pruned.surfaces());
    }

    /// Stops routing pointer events to the pruned modules `stale` and to the destroyed `surfaces`:
    /// a target that was pruned gets no further event, not even a leave.
    fn forget_pointer_on(&mut self, stale: &[ModuleId], surfaces: &[WlSurface]) {
        let on_stale = self
            .pointer_target
            .as_ref()
            .is_some_and(|(module_id, _, _)| stale.contains(module_id));
        let on_surface = self
            .pointer_surface
            .as_ref()
            .is_some_and(|surface| surfaces.contains(surface));
        if on_surface {
            self.pointer_surface = None;
        }
        if on_stale || on_surface {
            self.pointer_target = None;
            self.pointer_grab.cancel();
        }
    }
}
