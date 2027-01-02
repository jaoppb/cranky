//! Handling of one surface command on the Wayland side: the bar's own buffer, a module frame on its
//! own subsurface and, in composite mode, an embedded child's frame routed into its floating
//! parent's layers.
use super::command::SurfaceCommand;
use super::floating_anchor::to_i32;
use super::floating_surface::repaint;
use super::state::{WaylandState, allocate_buffer};
use super::types::Resume;
use crate::adapters::shm::{ShmBuffer, ShmSource};
use crate::ports::DisplayServerError;
use bar_paint::{commit_layers, handle_bar_layer, handle_composite_root};
pub(super) use convert::{Conversion, convert_floating, floating_embed, show_subsurfaces};
use cranky_config::domain::{Paint, Visibility};
use cranky_events::core::SurfaceKind;
use cranky_module_runtime::ports::SurfaceParent;
use cranky_render::layout_engine::domain::FloatingKind;
use subsurface::SubsurfaceFrame;
use wayland_client::QueueHandle;
use wayland_client::protocol::wl_subsurface::WlSubsurface;
use wayland_client::protocol::wl_surface::WlSurface;

mod bar_paint;
mod convert;
mod subsurface;

pub(super) fn copy_surface_data(shm_buffer: &mut ShmBuffer, src_data: &[u8]) {
    let data = shm_buffer.mmap_mut();
    let len = std::cmp::min(data.len(), src_data.len());
    if let Some(dest) = data.get_mut(..len)
        && let Some(src) = src_data.get(..len)
    {
        dest.copy_from_slice(src);
    }
}

/// Attaches `shm_buffer`'s back slot to `surface` at `scale`, damages all
/// of it and commits.
pub(super) fn attach_and_commit(surface: &WlSurface, shm_buffer: &ShmBuffer, scale: i32) {
    surface.set_buffer_scale(scale);
    surface.attach(Some(shm_buffer.current_buffer()), 0, 0);
    surface.damage_buffer(
        0,
        0,
        to_i32(shm_buffer.width()),
        to_i32(shm_buffer.height()),
    );
    surface.commit();
}

pub(super) fn handle_cmd(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    cmd: &SurfaceCommand,
) -> Result<(), DisplayServerError> {
    if state.shm.is_none() {
        return Ok(());
    }
    let Some(index) = bar_taking(state, cmd) else {
        return Ok(());
    };
    state.await_early_frame(index, cmd);
    place(state, queue_handle, (index, cmd))
}

/// Keeps or shows a frame kept earlier, which starts no wait.
pub(super) fn place_cmd(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    cmd: &SurfaceCommand,
) -> Result<(), DisplayServerError> {
    if state.shm.is_none() {
        return Ok(());
    }
    let Some(index) = bar_taking(state, cmd) else {
        return Ok(());
    };
    place(state, queue_handle, (index, cmd))
}

/// Keeps `cmd` for later when its bar at `index` cannot take it, else shows it.
fn place(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    (index, cmd): (usize, &SurfaceCommand),
) -> Result<(), DisplayServerError> {
    if hold_for_later(state, queue_handle, (index, cmd)) {
        return Ok(());
    }

    let composited = state
        .bars
        .get(index)
        .is_some_and(|bar| bar.canvas.children.paint() == Paint::Composite);
    match cmd.parent() {
        None if composited => handle_composite_root(state, queue_handle, cmd),
        None => handle_bar_surface(state, queue_handle, cmd),
        Some(SurfaceParent::Bar) if composited => {
            handle_bar_layer(state, cmd);
            Ok(())
        }
        Some(SurfaceParent::Floating(kind)) => {
            handle_floating_child(state, queue_handle, (kind, cmd))
        }
        Some(SurfaceParent::Bar) => handle_module_surface(state, queue_handle, cmd),
    }
}

/// Who commits the parent of a module's subsurface once the module's frame is attached.
#[derive(Debug, Clone, Copy)]
enum ParentCommit {
    /// The frame's own showing does.
    Now,
    /// The caller does, after every frame that goes out with this one.
    Later,
}

/// Attaches `held`, the frames the bar at `index` kept, so that they and what was already asked
/// of its layer surface take effect in one commit of that surface.
pub(super) fn commit_tree(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    (index, held): (usize, &[SurfaceCommand]),
) -> Result<(), DisplayServerError> {
    let composited = state
        .bars
        .get(index)
        .is_some_and(|bar| bar.canvas.children.paint() == Paint::Composite);
    if composited {
        return commit_layers(state, queue_handle, (index, held));
    }
    commit_subsurfaces(state, queue_handle, (index, held))
}

/// [`commit_tree`] with each module on a subsurface, synchronized until the parent's commit.
fn commit_subsurfaces(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    (index, held): (usize, &[SurfaceCommand]),
) -> Result<(), DisplayServerError> {
    let mut synced = Vec::new();
    for child in held.iter().filter(|command| command.parent().is_some()) {
        synced.extend(show_module(
            state,
            queue_handle,
            (child, ParentCommit::Later),
        )?);
    }
    match held.iter().find(|command| command.parent().is_none()) {
        Some(root) => handle_bar_surface(state, queue_handle, root)?,
        None => state
            .bars
            .get(index)
            .into_iter()
            .for_each(|bar| bar.surface.commit()),
    }
    synced.iter().for_each(WlSubsurface::set_desync);
    Ok(())
}

/// A frame of a module embedded in the floating surface `kind`, in the form that surface holds its
/// children in; before the surface exists, in the form it will open with.
fn handle_floating_child(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    (kind, cmd): (&FloatingKind, &SurfaceCommand),
) -> Result<(), DisplayServerError> {
    let embed = state.popup_config_for(cmd.bar(), cmd.monitor_id()).paint();
    let held = state
        .floating_surfaces
        .get(kind)
        .map_or(embed, |floating| floating.children.paint());
    if held != embed {
        convert_floating(state, kind, &Conversion::new(embed, queue_handle));
    }
    if embed == Paint::Composite {
        handle_composite_child(state, kind, cmd);
        return Ok(());
    }
    handle_module_surface(state, queue_handle, cmd)
}

/// Keeps `cmd`, the bar's own or a bar-embedded module's frame, when the bar at `index` cannot
/// take it yet because it is hidden, has not been configured, waits for its first buffer or waits
/// to resize; says
/// whether `cmd` was consumed. A frame for a popup of such a bar is dropped: its popups are
/// closed. The root's frame a shown bar waited for maps it.
fn hold_for_later(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    (index, cmd): (usize, &SurfaceCommand),
) -> bool {
    let Some(bar) = state.bars.get_mut(index) else {
        return false;
    };
    let mapped = bar.resume == Resume::Nothing;
    let kept_for_resize =
        bar.is_waiting() && !matches!(cmd.parent(), Some(SurfaceParent::Floating(_)));
    if bar.visibility == Visibility::Shown
        && bar.configure.is_configured()
        && mapped
        && !kept_for_resize
    {
        return false;
    }
    if matches!(cmd.parent(), None | Some(SurfaceParent::Bar)) {
        bar.held.insert(cmd.module_id(), cmd.clone());
    }
    if cmd.parent().is_none() && state.awaits_first_buffer(index) {
        state.attach_held_frames(index, queue_handle);
    }
    true
}

/// The index of `cmd`'s bar on its monitor, if that monitor has it.
fn bar_index(state: &WaylandState, cmd: &SurfaceCommand) -> Option<usize> {
    state.bar_position(cmd.bar(), cmd.monitor_id().as_str())
}

/// The index of `cmd`'s bar, which first takes from a root frame how far it reaches past the
/// bar, so that the surface that holds it is asked for before the frame is attached.
fn bar_taking(state: &mut WaylandState, cmd: &SurfaceCommand) -> Option<usize> {
    let index = bar_index(state, cmd)?;
    if cmd.parent().is_none() {
        state
            .bars
            .get_mut(index)?
            .take_overhang(cmd.frame().overhang());
    }
    Some(index)
}

/// The root module paints its own layer-surface buffer directly — no
/// subsurface, no parent (`SurfaceCommand::parent() == None`).
fn handle_bar_surface(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    cmd: &SurfaceCommand,
) -> Result<(), DisplayServerError> {
    // handle_cmd routes a frame here only once wl_shm is bound and its monitor has a bar.
    let (Some(shm), Some(bar)) = (
        state.shm.clone(),
        bar_index(state, cmd).and_then(|index| state.bars.get_mut(index)),
    ) else {
        return Ok(());
    };
    let size = *cmd.buffer().size();

    if bar.shm_buffer.width() != size.width() || bar.shm_buffer.height() != size.height() {
        let source = ShmSource::new(&shm, state.app_env.xdg_runtime_dir().as_path());
        bar.shm_buffer = allocate_buffer(source, size, queue_handle)?;
    }

    copy_surface_data(&mut bar.shm_buffer, cmd.buffer().data());
    bar.canvas.set_root(cmd.frame().clone());
    bar.canvas.follow_root_input(&bar.surface, bar.scale);
    attach_and_commit(&bar.surface, &bar.shm_buffer, bar.scale);
    bar.shm_buffer.swap_buffers();
    bar.canvas.content.attached();

    state.surface_to_id.insert(
        bar.surface.clone(),
        (cmd.module_id(), cmd.monitor_id().clone(), SurfaceKind::Bar),
    );

    Ok(())
}

/// Creates or updates a module's own subsurface, parented to whichever
/// physical surface `parent` names — `bar.surface` for a module embedded in
/// the bar tree, or a popup/panel's own surface for one embedded via
/// `ui.module(name)` inside `ui.popup`/`ui.panel` (gap 4). Scale still comes
/// from the bar's own monitor entry regardless of parent: scale is a
/// per-monitor property, not a per-surface one.
fn handle_module_surface(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    cmd: &SurfaceCommand,
) -> Result<(), DisplayServerError> {
    show_module(state, queue_handle, (cmd, ParentCommit::Now)).map(|_| ())
}

/// [`handle_module_surface`], the parent's commit made now or left to the caller, which then gets
/// the subsurface back to desynchronize after it.
fn show_module(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    (cmd, commit): (&SurfaceCommand, ParentCommit),
) -> Result<Option<WlSubsurface>, DisplayServerError> {
    let Some(frame) = SubsurfaceFrame::for_command(state, queue_handle, cmd)? else {
        return Ok(None);
    };
    // The parent surface not existing yet (a popup whose child rendered
    // before `ShowFloatingSurface` was processed) or not existing any more
    // (torn down after the child's last render) both mean: nothing to
    // parent against this frame. Drop it — the child resubmits on its own
    // next signal tick or bounds change.
    let Some((parent_surface, surface_kind)) = frame.parent_surface(state) else {
        return Ok(None);
    };
    let Some(module_surface) = frame.module_surface(state, &parent_surface)? else {
        return Ok(None);
    };
    let synced = match commit {
        ParentCommit::Now => {
            frame.present(module_surface, &parent_surface)?;
            None
        }
        ParentCommit::Later => Some(frame.cache(module_surface)?),
    };
    let ms_surface = module_surface.surface.clone();
    frame.remember(state);
    if let Some(kind) = surface_kind {
        state.surface_to_id.insert(ms_surface, frame.route(kind));
    }
    Ok(synced)
}

/// Records `cmd`'s pixels as a layer of the floating surface `kind` and
/// repaints it, or holds them pending until that surface exists. The layer's
/// origin is the child's logical position; scale comes from the monitor's bar.
/// No `surface_to_id` entry: the child has no surface of its own.
fn handle_composite_child(state: &mut WaylandState, kind: &FloatingKind, cmd: &SurfaceCommand) {
    // handle_cmd routes a frame here only once its monitor has a bar.
    let Some(bar_scale) = bar_index(state, cmd)
        .and_then(|index| state.bars.get(index))
        .map(|bar| bar.scale)
    else {
        return;
    };
    let layer = cmd.frame().clone();
    if let Some(floating) = state.floating_surfaces.get_mut(kind) {
        floating.children.remember(layer);
        repaint(floating, bar_scale);
    } else {
        state
            .pending_children
            .entry(kind.clone())
            .or_default()
            .upsert(layer);
    }
}

#[cfg(test)]
mod module_tests {
    use super::handle_module_surface;
    use crate::adapters::wayland::command::SurfaceCommand;
    use crate::adapters::wayland::tests::fixture::{Fake, lose_runtime_dir, solid};
    use crate::ports::DisplayServerError;
    use cranky_config::domain::Paint;
    use cranky_module_runtime::ports::SurfaceParent;
    use cranky_primitives::geometry::{Position, Size};
    use cranky_primitives::render::{ModuleFrame, PlacedBuffer};
    use cranky_primitives::{ModuleId, MonitorId};

    fn frame(size: Size) -> SurfaceCommand {
        let buffer = solid(size.width(), size.height(), [1; 4]);
        SurfaceCommand::new(
            ModuleFrame::new(
                ModuleId::new(2),
                MonitorId::new("DP-1"),
                PlacedBuffer::new(Position::new(0, 0), buffer),
            ),
            Some(SurfaceParent::Bar),
        )
    }

    /// A resubmission at a new size whose buffer cannot be allocated fails
    /// and keeps the module's old buffer.
    #[test]
    fn module_resize_without_memory_keeps_the_old_buffer() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        state.bars.push(fake.bar("DP-1", 1));
        let first = frame(Size::new(1, 1));
        handle_module_surface(&mut state, &fake.queue_handle, &first).expect("first frame");
        lose_runtime_dir(&mut state);
        let bigger = frame(Size::new(3, 2));
        let result = handle_module_surface(&mut state, &fake.queue_handle, &bigger);
        assert!(matches!(result, Err(DisplayServerError::Internal(_))));
        let module = &state.bars[0].canvas.children.surfaces_map()[&ModuleId::new(2)];
        assert_eq!(module.size, Size::new(1, 1));
        assert_eq!(module.shm_buffer.width(), 1);
    }
}

#[cfg(test)]
mod composite_tests {
    use super::*;
    use crate::adapters::wayland::surface_handler::handle_cmd;
    use crate::adapters::wayland::tests::fixture::{Fake, committed_bytes, popup_kind, solid};
    use cranky_config::domain::Paint;
    use cranky_module_runtime::ports::SurfaceParent;
    use cranky_primitives::render::{ModuleFrame, PlacedBuffer};
    use cranky_primitives::{ModuleId, MonitorId, Position, Size};

    fn child_cmd(kind: &FloatingKind, origin: Position) -> SurfaceCommand {
        SurfaceCommand::new(
            ModuleFrame::new(
                ModuleId::new(9),
                MonitorId::new("DP-1"),
                PlacedBuffer::new(origin, solid(1, 1, [1, 2, 3, 255])),
            ),
            Some(SurfaceParent::Floating(kind.clone())),
        )
    }

    /// A state with a bar on DP-1 and an open 2×1 popup over a grey base.
    fn with_open_popup(fake: &Fake, embed: Paint) -> (WaylandState, FloatingKind) {
        let mut state = fake.state(embed);
        state.bars.push(fake.bar("DP-1", 1));
        let kind = popup_kind();
        let mut floating =
            fake.floating_with((Size::new(2, 1), solid(2, 1, [5, 5, 5, 255])), embed);
        floating.configure.mark_configured();
        state.floating_surfaces.insert(kind.clone(), floating);
        (state, kind)
    }

    const BLENDED: [u8; 8] = [5, 5, 5, 255, 1, 2, 3, 255];

    #[test]
    fn child_before_configure_is_attached_blended_by_configure() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        state.bars.push(fake.bar("DP-1", 1));
        let kind = popup_kind();
        let floating = fake.floating(Size::new(2, 1), solid(2, 1, [5, 5, 5, 255]));
        let back = floating.shm_buffer.current_buffer().clone();
        state.floating_surfaces.insert(kind.clone(), floating);

        handle_composite_child(&mut state, &kind, &child_cmd(&kind, Position::new(1, 0)));

        let floating = state.floating_surfaces.get_mut(&kind).expect("floating");
        assert_eq!(
            floating.shm_buffer.current_buffer(),
            &back,
            "no commit/swap"
        );
        assert_eq!(floating.shm_buffer.mmap_mut().to_vec(), BLENDED.to_vec());
        fake.configure(&mut state, &kind);
        let floating = state.floating_surfaces.get_mut(&kind).expect("floating");
        assert!(floating.configure.is_configured());
        assert_eq!(committed_bytes(&mut floating.shm_buffer), BLENDED.to_vec());
    }

    #[test]
    fn child_origin_is_scaled_by_bar_scale() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        state.bars.push(fake.bar("DP-1", 2));
        let kind = popup_kind();
        let mut floating = fake.floating(Size::new(4, 2), solid(4, 2, [5, 5, 5, 255]));
        floating.configure.mark_configured();
        state.floating_surfaces.insert(kind.clone(), floating);

        handle_cmd(
            &mut state,
            &fake.queue_handle,
            &child_cmd(&kind, Position::new(1, 0)),
        )
        .expect("handled");

        let floating = state.floating_surfaces.get_mut(&kind).expect("floating");
        let mut expected = [5u8, 5, 5, 255].repeat(8);
        // Logical x=1 at scale 2 is physical x=2: bytes 8..12 of row 0.
        expected[8..12].copy_from_slice(&[1, 2, 3, 255]);
        assert_eq!(committed_bytes(&mut floating.shm_buffer), expected);
    }

    #[test]
    fn child_before_popup_is_held_pending() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        state.bars.push(fake.bar("DP-1", 1));
        let kind = popup_kind();

        handle_composite_child(&mut state, &kind, &child_cmd(&kind, Position::new(3, 4)));

        assert!(state.floating_surfaces.is_empty());
        let layer = state
            .pending_children
            .get(&kind)
            .and_then(|layers| layers.get(ModuleId::new(9)))
            .expect("pending layer");
        assert_eq!(layer.position(), Position::new(3, 4));
    }

    #[test]
    fn child_with_open_popup_is_layered_and_repainted() {
        let fake = Fake::new();
        let (mut state, kind) = with_open_popup(&fake, Paint::Composite);

        handle_composite_child(&mut state, &kind, &child_cmd(&kind, Position::new(1, 0)));

        assert!(state.pending_children.is_empty());
        assert!(state.surface_to_id.is_empty());
        let floating = state.floating_surfaces.get_mut(&kind).expect("floating");
        assert!(
            floating
                .children
                .composite_layers()
                .get(ModuleId::new(9))
                .is_some()
        );
        assert_eq!(
            committed_bytes(&mut floating.shm_buffer),
            vec![5, 5, 5, 255, 1, 2, 3, 255]
        );
    }

    #[test]
    fn composite_mode_routes_floating_child_to_layers() {
        let fake = Fake::new();
        let (mut state, kind) = with_open_popup(&fake, Paint::Composite);

        handle_cmd(
            &mut state,
            &fake.queue_handle,
            &child_cmd(&kind, Position::new(1, 0)),
        )
        .expect("handled");

        let floating = state.floating_surfaces.get(&kind).expect("floating");
        assert!(
            floating
                .children
                .composite_layers()
                .get(ModuleId::new(9))
                .is_some()
        );
        assert!(floating.children.subsurfaces().is_none());
    }

    #[test]
    fn subsurface_mode_uses_old_path() {
        let fake = Fake::new();
        let (mut state, kind) = with_open_popup(&fake, Paint::Subsurface);

        handle_cmd(
            &mut state,
            &fake.queue_handle,
            &child_cmd(&kind, Position::new(1, 0)),
        )
        .expect("handled");

        let floating = state.floating_surfaces.get(&kind).expect("floating");
        assert!(floating.children.layers().is_none());
        assert!(
            floating
                .children
                .surfaces_map()
                .contains_key(&ModuleId::new(9))
        );
    }
}
