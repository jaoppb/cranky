use super::bar_backdrop::on_backdrop_configure;
use super::bar_geometry::physical_size;
use super::bar_resize::SizeChange;
use super::bar_wait::Answer;
use super::state::WaylandState;
use super::types::{ModeAxes, WaylandBar, WaylandOutputInfo};
use super::unmap_barrier::SyncSource;
use crate::adapters::shm::{ShmBuffer, ShmSource};
use cranky_config::domain::Visibility;
use cranky_primitives::geometry::Size;
use tracing::debug;
use wayland_client::protocol::wl_output::{self, WlOutput};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::{
    self, ZwlrLayerSurfaceV1,
};

impl Dispatch<WlOutput, ()> for WaylandState {
    fn event(
        state: &mut Self,
        proxy: &WlOutput,
        event: wl_output::Event,
        (): &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        let Some(info) = state.outputs.iter_mut().find(|info| &info.output == proxy) else {
            return;
        };
        match event {
            wl_output::Event::Name { name } => info.name = name,
            wl_output::Event::Scale { factor } => info.scale = factor,
            wl_output::Event::Geometry { transform, .. } => {
                info.extent.set_axes(mode_axes(transform));
                return on_new_shape(state);
            }
            wl_output::Event::Mode {
                flags,
                width,
                height,
                ..
            } => {
                note_mode(info, flags, (width, height));
                return on_new_shape(state);
            }
            _ => return,
        }
        let (name, scale) = (info.name.clone(), info.scale);
        apply_output_scale(state, &name, scale);
    }
}

/// Publishes what a new mode or transform changes and asks for a render, which resizes the bars.
fn on_new_shape(state: &WaylandState) {
    state.publish_monitor_sizes();
    state.request_render();
}

/// How `transform` lays the mode's axes onto the logical ones.
const fn mode_axes(transform: WEnum<wl_output::Transform>) -> ModeAxes {
    use wl_output::Transform;
    match transform {
        WEnum::Value(
            Transform::_90 | Transform::_270 | Transform::Flipped90 | Transform::Flipped270,
        ) => ModeAxes::Swapped,
        _ => ModeAxes::AsIs,
    }
}

/// Records the mode of `info` when it is the current one, which sizes the output where the
/// compositor reports no logical size.
fn note_mode(
    info: &mut WaylandOutputInfo,
    flags: WEnum<wl_output::Mode>,
    (width, height): (i32, i32),
) {
    let is_current = matches!(flags, WEnum::Value(mode) if mode.contains(wl_output::Mode::Current));
    let (Ok(width), Ok(height)) = (u32::try_from(width), u32::try_from(height)) else {
        return;
    };
    if is_current {
        info.extent.set_mode(Size::new(width, height));
    }
}

/// Gives every bar on output `name` buffer scale `scale`, and publishes it
/// as that monitor's scale; an output with no name yet is left alone.
fn apply_output_scale(state: &mut WaylandState, name: &str, scale: i32) {
    if name.is_empty() {
        return;
    }
    for bar in state.bars.iter_mut().filter(|bar| bar.output_name == name) {
        bar.scale = scale;
        bar.surface.set_buffer_scale(scale);
    }
    state.publish_scale(name, scale);
    state.publish_monitor_sizes();
}

/// A layer surface's configure to `size`, already acknowledged.
struct LayerConfigure<'a> {
    layer_surface: &'a ZwlrLayerSurfaceV1,
    size: Size,
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        proxy: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        (): &(),
        conn: &Connection,
        queue_handle: &QueueHandle<Self>,
    ) {
        let zwlr_layer_surface_v1::Event::Configure {
            serial,
            width,
            height,
        } = event
        else {
            return;
        };
        let syncs = SyncSource::new(conn.display(), queue_handle.clone());
        if !state.admits_configure(proxy, syncs) {
            return;
        }
        proxy.ack_configure(serial);
        let size = Size::new(width, height);
        if on_backdrop_configure(state, proxy, size) {
            return;
        }
        let configure = LayerConfigure {
            layer_surface: proxy,
            size,
        };
        on_layer_surface_configure(state, &configure, queue_handle);
    }
}

/// Opens the configure gate of the bar `configure` is for; a size the
/// compositor chose then becomes the bar's, with a buffer of that size, and
/// asks for a render. The frames the bar held meanwhile are attached, unless
/// the bar is off the screen.
fn on_layer_surface_configure(
    state: &mut WaylandState,
    configure: &LayerConfigure<'_>,
    queue_handle: &QueueHandle<WaylandState>,
) {
    let opened = open_gate(state, configure, queue_handle);
    if let Some(index) = opened {
        state.publish_surface_size(index);
    }
    if let Some(index) = opened.filter(|&index| state.is_on_screen(index)) {
        state.attach_held_frames(index, queue_handle);
    }
}

/// Opens the gate of the bar `configure` is for and gives it the size it carries; the index of
/// that bar, or `None` when no bar owns the layer surface or its gate stays shut.
fn open_gate(
    state: &mut WaylandState,
    configure: &LayerConfigure<'_>,
    queue_handle: &QueueHandle<WaylandState>,
) -> Option<usize> {
    let index = state
        .bars
        .iter()
        .position(|bar| &bar.layer_surface == configure.layer_surface)?;
    let bar = state.bars.get_mut(index)?;
    if !answers_the_bar(bar, configure.size) {
        return None;
    }
    let (width, height) = (configure.size.width(), configure.size.height());
    if width == 0 || height == 0 {
        return Some(index);
    }
    let old_size = (bar.width, bar.height);
    (bar.width, bar.height) = (width, height);
    if old_size != (width, height) {
        let runtime_dir = state.app_env.xdg_runtime_dir().as_path();
        let source = state
            .shm
            .as_ref()
            .map(|shm| ShmSource::new(shm, runtime_dir));
        reallocate_bar_buffer(bar, source, queue_handle);
    }
    state.request_render();
    Some(index)
}

/// Opens the gate of `bar` to a configure of `configured` just read, unless a later request
/// replaced the size it answers, or a show found the surface's creation configure still unread:
/// the size recorded for it goes out now, and its own configure is owed.
fn answers_the_bar(bar: &mut WaylandBar, configured: Size) -> bool {
    let current = Size::new(bar.width, bar.height);
    let answer = bar.unconfirmed.answer(configured, current);
    if bar.visibility == Visibility::Shown && bar.adopt_recorded() == SizeChange::Changed {
        return false;
    }
    if answer == Answer::Older {
        return false;
    }
    bar.configure.mark_configured();
    true
}

/// Gives `bar` a buffer of its new size from `source`, keeping the old one
/// when there is no source or the allocation fails.
fn reallocate_bar_buffer(
    bar: &mut WaylandBar,
    source: Option<ShmSource<'_>>,
    queue_handle: &QueueHandle<WaylandState>,
) {
    debug!("Bar resized to {}x{}", bar.width, bar.height);
    let Some(source) = source else {
        return;
    };
    let size = physical_size(Size::new(bar.width, bar.height), bar.scale);
    let Ok(new_shm) = ShmBuffer::new(source, size, queue_handle) else {
        return;
    };
    bar.shm_buffer = new_shm;
    bar.shm_buffer.blank();
    // The next root frame is painted, whatever the blend last showed.
    bar.canvas.forget_blend();
}

#[cfg(test)]
mod tests {
    use crate::adapters::wayland::state::WaylandState;
    use crate::adapters::wayland::tests::fixture::wire::id;
    use crate::adapters::wayland::tests::fixture::{Fake, lose_runtime_dir};
    use crate::adapters::wayland::types::ConfigureGate;
    use cranky_config::domain::Paint;
    use cranky_primitives::MonitorId;
    use cranky_primitives::geometry::{Scale, Size};
    use cranky_render::layout_engine::domain::DisplayCommand;
    use wayland_client::WEnum;
    use wayland_client::protocol::wl_output::{self, WlOutput};
    use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1;

    /// `zwlr_layer_surface_v1.ack_configure`.
    const ACK_CONFIGURE: u16 = 6;

    fn published_scale(state: &WaylandState, name: &str) -> Option<Scale> {
        state
            .hub
            .monitor_scales_rx()
            .borrow()
            .get(&MonitorId::new(name))
            .copied()
    }

    /// A state with a bar on DP-1 and an unnamed output, and that output.
    fn with_unnamed_output(fake: &Fake) -> (WaylandState, WlOutput) {
        let mut state = fake.state(Paint::Composite);
        state.bars.push(fake.bar("DP-1", 1));
        state.outputs.push(fake.output_info(7, ""));
        let output = state.outputs[0].output.clone();
        (state, output)
    }

    fn published_size(state: &WaylandState, name: &str) -> Option<Size> {
        let sizes = state.hub.monitor_sizes_rx();
        sizes.borrow().get(&MonitorId::new(name)).copied()
    }

    fn turned(transform: wl_output::Transform) -> wl_output::Event {
        wl_output::Event::Geometry {
            x: 0,
            y: 0,
            physical_width: 0,
            physical_height: 0,
            subpixel: WEnum::Value(wl_output::Subpixel::Unknown),
            make: String::new(),
            model: String::new(),
            transform: WEnum::Value(transform),
        }
    }

    /// The size DP-1 publishes once `output` is turned by `transform`.
    fn size_after_turn(
        fake: &Fake,
        (state, output): (&mut WaylandState, &WlOutput),
        transform: wl_output::Transform,
    ) -> Option<Size> {
        fake.deliver(state, (output, turned(transform)));
        published_size(state, "DP-1")
    }

    /// A state whose unnamed output has a 3840x2160 current mode, and that output.
    fn with_mode(fake: &Fake) -> (WaylandState, WlOutput) {
        let (mut state, output) = with_unnamed_output(fake);
        let mode = wl_output::Event::Mode {
            flags: WEnum::Value(wl_output::Mode::Current),
            width: 3840,
            height: 2160,
            refresh: 60_000,
        };
        fake.deliver(&mut state, (&output, mode));
        (state, output)
    }

    fn name_dp1(fake: &Fake, state: &mut WaylandState, output: &WlOutput) {
        let name = "DP-1".to_string();
        fake.deliver(state, (output, wl_output::Event::Name { name }));
    }

    /// Without a logical size, an output's size is its mode divided by its scale, published
    /// once it has a name and withdrawn with it.
    #[test]
    fn output_size_is_published_once_the_output_is_named_until_it_goes() {
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let (mut state, output) = with_mode(&fake);
            assert_eq!(published_size(&state, "DP-1"), None);
            name_dp1(&fake, &mut state, &output);
            assert_eq!(published_size(&state, "DP-1"), Some(Size::new(3840, 2160)));
            fake.deliver(&mut state, (&output, wl_output::Event::Scale { factor: 2 }));
            assert_eq!(published_size(&state, "DP-1"), Some(Size::new(1920, 1080)));
            state.outputs.clear();
            state.forget_scale("DP-1");
            assert_eq!(published_size(&state, "DP-1"), None);
        });
    }

    /// A quarter turn, flipped or not, swaps the sides; a half turn does not.
    #[test]
    fn output_size_follows_the_transform() {
        use wl_output::Transform;
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let (mut state, output) = with_mode(&fake);
            name_dp1(&fake, &mut state, &output);
            let mut size_turned =
                |transform| size_after_turn(&fake, (&mut state, &output), transform);
            let quarters = [
                Transform::_90,
                Transform::_270,
                Transform::Flipped90,
                Transform::Flipped270,
            ];
            let halves = [Transform::Normal, Transform::_180, Transform::Flipped180];
            let turned = quarters.map(&mut size_turned);
            assert_eq!(turned, [Some(Size::new(2160, 3840)); 4]);
            let kept = halves.map(&mut size_turned);
            assert_eq!(kept, [Some(Size::new(3840, 2160)); 3]);
        });
    }

    /// An output's scale is published, and given to its bar, only once the
    /// output has a name; every later scale follows.
    #[test]
    fn output_scale_is_published_once_the_output_is_named() {
        let fake = Fake::new();
        let (mut state, output) = with_unnamed_output(&fake);
        fake.deliver(&mut state, (&output, wl_output::Event::Scale { factor: 2 }));
        assert_eq!(state.outputs[0].scale, 2);
        assert_eq!(published_scale(&state, "DP-1"), None);
        assert_eq!(state.bars[0].scale, 1);
        let name = "DP-1".to_string();
        fake.deliver(&mut state, (&output, wl_output::Event::Name { name }));
        assert_eq!(published_scale(&state, "DP-1"), Some(Scale::new(2.0)));
        assert_eq!(state.bars[0].scale, 2);
        fake.deliver(&mut state, (&output, wl_output::Event::Scale { factor: 3 }));
        fake.deliver(&mut state, (&output, wl_output::Event::Done));
        assert_eq!(published_scale(&state, "DP-1"), Some(Scale::new(3.0)));
        assert_eq!(state.bars[0].scale, 3);
    }

    /// An empty name publishes nothing, and events for an output the state
    /// does not know change nothing.
    #[test]
    fn unnamed_or_unknown_output_publishes_no_scale() {
        let fake = Fake::new();
        let (mut state, output) = with_unnamed_output(&fake);
        let name = String::new();
        fake.deliver(&mut state, (&output, wl_output::Event::Name { name }));
        let unknown = fake.output_info(8, "").output;
        fake.deliver(
            &mut state,
            (&unknown, wl_output::Event::Scale { factor: 2 }),
        );
        assert!(state.hub.monitor_scales_rx().borrow().is_empty());
        assert_eq!(state.outputs[0].scale, 1);
    }

    /// The surface sizes the hub holds.
    fn published_sizes(state: &WaylandState) -> Vec<Size> {
        let sizes = state.hub.surface_sizes_rx();
        sizes.borrow().values().copied().collect()
    }

    /// A configure publishes the size of the surface it is for, keeping the bar's own where the
    /// compositor leaves it the choice, and the output's removal withdraws it.
    #[test]
    fn layer_surface_configure_publishes_the_surface_size_until_its_output_goes() {
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let mut state = fake.state(Paint::Composite);
            state.bars.push(fake.bar("DP-1", 1));
            fake.configure_bar(&mut state, Size::new(3, 2));
            assert_eq!(published_sizes(&state), [Size::new(3, 2)]);
            fake.configure_bar(&mut state, Size::new(0, 0));
            assert_eq!(published_sizes(&state), [Size::new(3, 2)]);
            state.forget_scale("DP-1");
            assert_eq!(published_sizes(&state), []);
        });
    }

    /// A configure to a new size resizes the bar, gives it a buffer of that
    /// size and asks for a render.
    #[test]
    fn layer_surface_configure_to_a_new_size_reallocates_and_requests_a_render() {
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let mut state = fake.state(Paint::Composite);
            let (command_tx, mut command_rx) = tokio::sync::mpsc::channel(1);
            state.command_tx = command_tx;
            state.bars.push(fake.bar("DP-1", 1));
            fake.configure_bar(&mut state, Size::new(3, 2));
            let bar = &state.bars[0];
            assert_eq!((bar.width, bar.height), (3, 2));
            assert_eq!((bar.shm_buffer.width(), bar.shm_buffer.height()), (3, 2));
            let command = command_rx.recv().await;
            assert!(matches!(command, Some(DisplayCommand::RequestRender)));
        });
    }

    /// On a scaled output the buffer is the configured size times the scale, so an odd size never
    /// leaves the compositor a buffer that is not a multiple of the buffer scale.
    #[test]
    fn layer_surface_configure_on_a_scaled_output_allocates_scaled_buffer() {
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let mut state = fake.state(Paint::Composite);
            state.bars.push(fake.bar("DP-1", 2));
            fake.configure_bar(&mut state, Size::new(40, 675));
            let bar = &state.bars[0];
            assert_eq!((bar.width, bar.height), (40, 675));
            assert_eq!(
                (bar.shm_buffer.width(), bar.shm_buffer.height()),
                (80, 1350)
            );
        });
    }

    /// A resize whose buffer cannot be allocated keeps the old buffer but
    /// records the new size.
    #[test]
    fn layer_surface_resize_without_memory_keeps_the_old_buffer() {
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let mut state = fake.state(Paint::Composite);
            state.bars.push(fake.bar("DP-1", 1));
            lose_runtime_dir(&mut state);
            fake.configure_bar(&mut state, Size::new(3, 2));
            let bar = &state.bars[0];
            assert_eq!((bar.width, bar.height), (3, 2));
            assert_eq!((bar.shm_buffer.width(), bar.shm_buffer.height()), (1, 1));
        });
    }

    /// A configure at the bar's own size keeps its buffer.
    #[test]
    fn layer_surface_configure_at_the_same_size_keeps_the_buffer() {
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let mut state = fake.state(Paint::Composite);
            state.bars.push(fake.bar("DP-1", 1));
            let buffer = state.bars[0].shm_buffer.current_buffer().clone();
            fake.configure_bar(&mut state, Size::new(1, 1));
            assert_eq!(state.bars[0].shm_buffer.current_buffer(), &buffer);
        });
    }

    /// A configure for a layer surface no bar owns is acknowledged and
    /// nothing else.
    #[test]
    fn layer_surface_configure_of_no_bar_is_only_acknowledged() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let mut bar = fake.bar("DP-1", 1);
        bar.configure = ConfigureGate::Pending;
        state.bars.push(bar);
        let stranger_bar = fake.bar("HDMI-A-1", 1);
        let stranger = stranger_bar.layer_surface.clone();
        fake.requests();
        let configure = zwlr_layer_surface_v1::Event::Configure {
            serial: 4,
            width: 3,
            height: 2,
        };
        fake.deliver(&mut state, (&stranger, configure));
        let acks: Vec<(u32, u32)> = fake
            .requests()
            .iter()
            .filter(|request| request.opcode == ACK_CONFIGURE)
            .map(|request| (request.object, request.arg))
            .collect();
        assert_eq!(acks, vec![(id(&stranger), 4)]);
        assert_eq!(state.bars[0].configure, ConfigureGate::Pending);
    }

    /// A `closed` event changes nothing.
    #[test]
    fn layer_surface_closed_changes_nothing() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let mut bar = fake.bar("DP-1", 1);
        bar.configure = ConfigureGate::Pending;
        let layer_surface = bar.layer_surface.clone();
        state.bars.push(bar);
        fake.deliver(
            &mut state,
            (&layer_surface, zwlr_layer_surface_v1::Event::Closed),
        );
        assert_eq!(state.bars[0].configure, ConfigureGate::Pending);
        assert_eq!((state.bars[0].width, state.bars[0].height), (1, 1));
    }

    /// The layer surface's first `configure` opens the bar's configure gate.
    /// A zero size leaves the bar's size to the client, so no resize (and no
    /// render request, which needs a runtime) follows.
    #[test]
    fn layer_surface_configure_marks_the_bar_configured() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let mut bar = fake.bar("DP-1", 1);
        bar.configure = ConfigureGate::Pending;
        state.bars.push(bar);
        fake.configure_bar(&mut state, Size::new(0, 0));
        assert_eq!(state.bars[0].configure, ConfigureGate::Configured);
        assert_eq!((state.bars[0].width, state.bars[0].height), (1, 1));
    }

    /// A resize with no `wl_shm` bound keeps the old buffer but records the
    /// new size and asks for a render.
    #[test]
    fn layer_surface_resize_without_shm_keeps_the_old_buffer() {
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let mut state = fake.state(Paint::Composite);
            let (command_tx, mut command_rx) = tokio::sync::mpsc::channel(1);
            state.command_tx = command_tx;
            state.shm = None;
            state.bars.push(fake.bar("DP-1", 1));
            fake.configure_bar(&mut state, Size::new(3, 2));
            let bar = &state.bars[0];
            assert_eq!((bar.width, bar.height), (3, 2));
            assert_eq!((bar.shm_buffer.width(), bar.shm_buffer.height()), (1, 1));
            let command = command_rx.recv().await;
            assert!(matches!(command, Some(DisplayCommand::RequestRender)));
        });
    }
}
