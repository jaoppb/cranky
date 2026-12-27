//! The registry and the object events: binding the announced globals, removing a bar when its output
//! goes away, ignoring the events of the objects that need no handling and marking a buffer free
//! when the compositor releases it.
use super::dispatch_xdg_output::MANAGER_VERSION;
use super::state::WaylandState;
use super::types::{OutputExtent, WaylandOutputInfo};
use crate::adapters::shm::BufferUserData;
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_region::WlRegion;
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_shm::WlShm;
use wayland_client::protocol::wl_shm_pool::WlShmPool;
use wayland_client::protocol::wl_subcompositor::WlSubcompositor;
use wayland_client::protocol::wl_subsurface::WlSubsurface;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_registry, wl_shm, wl_shm_pool, wl_subcompositor, wl_subsurface,
    wl_surface,
};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, delegate_noop};
use wayland_protocols::wp::alpha_modifier::v1::client::{
    wp_alpha_modifier_surface_v1::WpAlphaModifierSurfaceV1, wp_alpha_modifier_v1::WpAlphaModifierV1,
};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1;
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::ZwlrLayerShellV1;

delegate_noop!(WaylandState: WlRegion);
delegate_noop!(WaylandState: WpViewporter);
delegate_noop!(WaylandState: WpViewport);
delegate_noop!(WaylandState: WpAlphaModifierV1);
delegate_noop!(WaylandState: WpAlphaModifierSurfaceV1);

impl Dispatch<WlRegistry, ()> for WaylandState {
    fn event(
        state: &mut Self,
        proxy: &WlRegistry,
        event: wl_registry::Event,
        _data: &(),
        _conn: &Connection,
        queue_handle: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => {
                let global = AnnouncedGlobal {
                    registry: proxy,
                    name,
                    version,
                    queue_handle,
                };
                on_global(state, &interface, &global);
            }
            wl_registry::Event::GlobalRemove { name } => on_global_remove(state, name),
            _ => {}
        }
    }
}

/// A global the registry announced, with what binding it takes.
struct AnnouncedGlobal<'a> {
    registry: &'a WlRegistry,
    name: u32,
    version: u32,
    queue_handle: &'a QueueHandle<WaylandState>,
}

impl AnnouncedGlobal<'_> {
    /// Binds the global at the version it was announced with.
    fn bind<I>(&self) -> I
    where
        I: Proxy + 'static,
        WaylandState: Dispatch<I, ()>,
    {
        self.bind_at_most(self.version)
    }

    /// Binds the global at its announced version, or `max_version` if lower.
    fn bind_at_most<I>(&self, max_version: u32) -> I
    where
        I: Proxy + 'static,
        WaylandState: Dispatch<I, ()>,
    {
        let version = u32::min(self.version, max_version);
        self.registry
            .bind(self.name, version, self.queue_handle, ())
    }
}

/// Binds `global` if it is one of the interfaces the bar uses; an output is
/// recorded unnamed, at scale 1, until its own events arrive.
fn on_global(state: &mut WaylandState, interface: &str, global: &AnnouncedGlobal<'_>) {
    match interface {
        "wl_compositor" => state.compositor = Some(global.bind()),
        "wl_shm" => state.shm = Some(global.bind()),
        "zwlr_layer_shell_v1" => state.layer_shell = Some(global.bind()),
        "xdg_wm_base" => state.xdg_wm_base = Some(global.bind_at_most(5)),
        "wl_subcompositor" => state.subcompositor = Some(global.bind()),
        "wp_alpha_modifier_v1" => state.outputs.alpha_modifier = Some(global.bind_at_most(1)),
        "wp_viewporter" => state.outputs.viewporter = Some(global.bind_at_most(1)),
        "zxdg_output_manager_v1" => {
            state.outputs.manager = Some(global.bind_at_most(MANAGER_VERSION));
        }
        "wl_output" => state.outputs.push(WaylandOutputInfo {
            global_id: global.name,
            output: global.bind(),
            name: String::new(),
            scale: 1,
            extent: OutputExtent::default(),
            xdg_output: None,
        }),
        "wl_seat" => state.seat = Some(global.bind()),
        "xdg_activation_v1" => state.pointer.activation = Some(global.bind_at_most(1)),
        "wp_cursor_shape_manager_v1" => bind_cursor(state, global),
        _ => return,
    }
    state.track_output_sizes(global.queue_handle);
}

/// Binds the cursor-shape manager, at the version whose shapes are all the CSS ones.
fn bind_cursor(state: &mut WaylandState, global: &AnnouncedGlobal<'_>) {
    state
        .pointer
        .bind(global.bind_at_most(1), global.queue_handle.clone());
}

/// Forgets the output that was global `name`, if it was one: destroys its
/// bars, releases it, withdraws its scale and asks for a render.
fn on_global_remove(state: &mut WaylandState, name: u32) {
    let Some(pos) = state.outputs.iter().position(|info| info.global_id == name) else {
        return;
    };
    let info = state.outputs.remove(pos);
    state.destroy_bars_on(&info.name);
    if let Some(xdg_output) = info.xdg_output {
        xdg_output.destroy();
    }
    info.output.release();
    if !info.name.is_empty() {
        state.forget_scale(&info.name);
    }
    state.request_render();
}

impl Dispatch<WlCompositor, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &WlCompositor,
        _: wl_compositor::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlShm, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &WlShm,
        _: wl_shm::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrLayerShellV1, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &ZwlrLayerShellV1,
        _: zwlr_layer_shell_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSubcompositor, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &WlSubcompositor,
        _: wl_subcompositor::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSubsurface, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &WlSubsurface,
        _: wl_subsurface::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSurface, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &WlSurface,
        _: wl_surface::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlBuffer, BufferUserData> for WaylandState {
    fn event(
        _: &mut Self,
        _: &WlBuffer,
        event: wl_buffer::Event,
        data: &BufferUserData,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let wl_buffer::Event::Release = event else {
            return;
        };
        data.mark_released();
        tracing::trace!("WlBuffer released by compositor");
    }
}

impl Dispatch<WlShmPool, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &WlShmPool,
        _: wl_shm_pool::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

#[cfg(test)]
mod dispatch_registry_tests {
    use crate::adapters::wayland::state::WaylandState;
    use crate::adapters::wayland::tests::fixture::Fake;
    use crate::adapters::wayland::tests::fixture::wire::id;
    use cranky_config::domain::Paint;
    use cranky_primitives::geometry::Scale;
    use cranky_primitives::{ModuleId, MonitorId};
    use cranky_render::layout_engine::domain::DisplayCommand;
    use wayland_client::Proxy;
    use wayland_client::protocol::wl_registry::{self, WlRegistry};

    /// Delivers `event` through the real `wl_registry` dispatch handler.
    fn deliver(fake: &Fake, state: &mut WaylandState, event: wl_registry::Event) {
        let registry: WlRegistry = fake
            .connection()
            .display()
            .get_registry(&fake.queue_handle, ());
        fake.deliver(state, (&registry, event));
    }

    fn remove(fake: &Fake, state: &mut WaylandState, name: u32) {
        deliver(fake, state, wl_registry::Event::GlobalRemove { name });
    }

    /// A state with no global bound, after `announced` were announced.
    fn announced(fake: &Fake, announced: &[(u32, &str, u32)]) -> WaylandState {
        let mut state = fake.state(Paint::Composite);
        (state.compositor, state.subcompositor, state.layer_shell) = (None, None, None);
        (state.xdg_wm_base, state.shm) = (None, None);
        for &(name, interface, version) in announced {
            let interface = interface.to_string();
            let global = wl_registry::Event::Global {
                name,
                interface,
                version,
            };
            deliver(fake, &mut state, global);
        }
        state
    }

    /// One global of each interface the bar binds, and one it ignores.
    const ANNOUNCED: [(u32, &str, u32); 10] = [
        (1, "wl_compositor", 4),
        (2, "wl_shm", 1),
        (3, "zwlr_layer_shell_v1", 4),
        (4, "xdg_wm_base", 6),
        (5, "wl_subcompositor", 1),
        (6, "wl_output", 4),
        (7, "wl_seat", 7),
        (8, "wp_viewporter", 1),
        (9, "wp_fractional_scale_manager_v1", 1),
        (10, "wp_alpha_modifier_v1", 1),
    ];

    /// Each announced global the bar uses is bound, `xdg_wm_base` at version
    /// 5 at most, each output recorded unnamed at scale 1; the rest are
    /// ignored.
    #[test]
    fn announced_globals_are_bound_by_interface() {
        let fake = Fake::new();
        let state = announced(&fake, &ANNOUNCED);
        let versions = [
            state.compositor.as_ref().map(Proxy::version),
            state.shm.as_ref().map(Proxy::version),
            state.layer_shell.as_ref().map(Proxy::version),
            state.xdg_wm_base.as_ref().map(Proxy::version),
            state.subcompositor.as_ref().map(Proxy::version),
            state.seat.as_ref().map(Proxy::version),
        ];
        assert_eq!(versions, [4, 1, 4, 5, 1, 7].map(Some));
        assert_eq!(
            state.outputs.viewporter.as_ref().map(Proxy::version),
            Some(1)
        );
        assert_eq!(
            state.outputs.alpha_modifier.as_ref().map(Proxy::version),
            Some(1)
        );
        let outputs: Vec<(u32, &str, i32)> = state
            .outputs
            .iter()
            .map(|info| (info.global_id, info.name.as_str(), info.scale))
            .collect();
        assert_eq!(outputs, vec![(6, "", 1)]);
    }

    /// A state with output 7 on DP-1, its bar with one module surface and its
    /// published scale, and the wire ids of what removing it releases, in
    /// release order.
    fn with_output_bar(fake: &Fake) -> (WaylandState, [u32; 5]) {
        let mut state = fake.state(Paint::Composite);
        state.outputs.push(fake.output_info(7, "DP-1"));
        let mut bar = fake.bar("DP-1", 1);
        let module = fake.module_surface(&bar.surface);
        let released = [
            id(&module.subsurface),
            id(&module.surface),
            id(&bar.layer_surface),
            id(&bar.surface),
            id(&state.outputs[0].output),
        ];
        bar.canvas
            .children
            .surfaces_map_mut()
            .insert(ModuleId::new(2), module);
        state.bars.push(bar);
        let scales = [(MonitorId::new("DP-1"), Scale::new(2.0))].into();
        state.hub.monitor_scales_tx().send(scales).expect("scales");
        (state, released)
    }

    /// Removing an output's global destroys its bar and module surfaces,
    /// releases the output, forgets its scale and asks for a render.
    #[test]
    fn removed_output_loses_its_bar_and_its_scale() {
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let (mut state, released) = with_output_bar(&fake);
            let (command_tx, mut command_rx) = tokio::sync::mpsc::channel(1);
            state.command_tx = command_tx;
            fake.requests();
            remove(&fake, &mut state, 7);
            assert!(state.outputs.is_empty());
            assert!(state.bars.is_empty());
            assert!(state.hub.monitor_scales_rx().borrow().is_empty());
            let sent: Vec<u32> = fake
                .requests()
                .iter()
                .map(|request| request.object)
                .filter(|object| released.contains(object))
                .collect();
            assert_eq!(sent, released.to_vec());
            let command = command_rx.recv().await;
            assert!(matches!(command, Some(DisplayCommand::RequestRender)));
        });
    }

    /// Removing a global that is no known output changes nothing; removing
    /// an unnamed output leaves the published scales alone.
    #[test]
    fn removed_unknown_or_unnamed_output_keeps_the_scales() {
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let mut state = fake.state(Paint::Composite);
            state.outputs.push(fake.output_info(7, ""));
            let scales_rx = state.hub.monitor_scales_rx();
            remove(&fake, &mut state, 9);
            assert_eq!(state.outputs.len(), 1);
            remove(&fake, &mut state, 7);
            assert!(state.outputs.is_empty());
            assert!(!scales_rx.has_changed().expect("hub alive"));
        });
    }

    /// Removing a named output whose scale was never published leaves the
    /// published scales alone.
    #[test]
    fn removed_output_without_a_published_scale_keeps_the_scales() {
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let mut state = fake.state(Paint::Composite);
            state.outputs.push(fake.output_info(7, "DP-1"));
            let scales_rx = state.hub.monitor_scales_rx();
            remove(&fake, &mut state, 7);
            assert!(state.outputs.is_empty());
            assert!(!scales_rx.has_changed().expect("hub alive"));
        });
    }
}

#[cfg(test)]
mod dispatch_objects_tests {
    use crate::adapters::shm::BufferUserData;
    use crate::adapters::wayland::state::WaylandState;
    use crate::adapters::wayland::tests::fixture::Fake;
    use cranky_config::domain::Paint;
    use cranky_primitives::geometry::Size;
    use wayland_client::protocol::wl_buffer::{self, WlBuffer};
    use wayland_client::{Dispatch, Proxy};

    fn user_data(buffer: &WlBuffer) -> BufferUserData {
        buffer
            .data::<BufferUserData>()
            .expect("buffer user data")
            .clone()
    }

    /// The release event frees the slot the compositor held.
    #[test]
    fn buffer_release_frees_its_slot() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let mut shm = fake.shm_buffer(Size::new(1, 1));
        let held = shm.current_buffer().clone();
        shm.swap_buffers();
        let data = user_data(&held);
        assert!(data.is_busy());
        <WaylandState as Dispatch<WlBuffer, BufferUserData>>::event(
            &mut state,
            &held,
            wl_buffer::Event::Release,
            &data,
            fake.connection(),
            &fake.queue_handle,
        );
        assert!(!data.is_busy());
    }

    /// A back slot the compositor still holds is drawn into anyway, whole.
    #[test]
    fn busy_back_slot_is_still_drawn_into() {
        let fake = Fake::new();
        let mut shm = fake.shm_buffer(Size::new(2, 1));
        shm.swap_buffers();
        shm.swap_buffers();
        assert!(user_data(shm.current_buffer()).is_busy());
        let frame = shm.mmap_mut();
        assert_eq!(frame.len(), 8);
        frame.fill(7);
        assert_eq!(shm.mmap_mut(), &[7; 8]);
    }

    /// Both slots come from one pool two frames long: the first at offset 0,
    /// the second right after it, each a whole frame.
    #[test]
    fn buffer_slots_split_one_pool() {
        let fake = Fake::new();
        fake.requests();
        let _shm = fake.shm_buffer(Size::new(3, 2));
        let requests = fake.requests();
        let [pool, first, second] = requests.as_slice() else {
            panic!("expected create_pool and two create_buffer: {requests:?}");
        };
        assert_eq!(pool.args[1], 48);
        for (slot, offset) in [(first, 0), (second, 24)] {
            assert_eq!(slot.object, pool.arg);
            assert_eq!(slot.args[1..], [offset, 3, 2]);
        }
    }
}
