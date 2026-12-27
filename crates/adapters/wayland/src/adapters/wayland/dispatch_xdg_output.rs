//! The logical size of each output, from `zxdg_output_manager_v1`: correct under fractional
//! scaling, where an output's mode divided by its scale is not.
use super::state::WaylandState;
use cranky_primitives::geometry::Size;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::{self, ZxdgOutputManagerV1},
    zxdg_output_v1::{self, ZxdgOutputV1},
};

/// The newest `zxdg_output_manager_v1` version the adapter binds: from 3 on `wl_output.done`
/// replaces the output's own `done`, which the adapter does not wait for.
pub(super) const MANAGER_VERSION: u32 = 3;

impl WaylandState {
    /// Asks the manager for the `zxdg_output_v1` of every output that has none, when there is a
    /// manager.
    pub(super) fn track_output_sizes(&mut self, queue_handle: &QueueHandle<Self>) {
        let Some(manager) = self.outputs.manager.clone() else {
            return;
        };
        for info in self
            .outputs
            .iter_mut()
            .filter(|info| info.xdg_output.is_none())
        {
            info.xdg_output = Some(manager.get_xdg_output(&info.output, queue_handle, ()));
        }
    }
}

impl Dispatch<ZxdgOutputManagerV1, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &ZxdgOutputManagerV1,
        _: zxdg_output_manager_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZxdgOutputV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        proxy: &ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let zxdg_output_v1::Event::LogicalSize { width, height } = event else {
            return;
        };
        let (Ok(width), Ok(height)) = (u32::try_from(width), u32::try_from(height)) else {
            return;
        };
        let Some(info) = state.outputs.iter_mut().find(|info| {
            info.xdg_output
                .as_ref()
                .is_some_and(|known| known.id() == proxy.id())
        }) else {
            return;
        };
        info.extent.set_logical(Size::new(width, height));
        state.publish_monitor_sizes();
        state.request_render();
    }
}

#[cfg(test)]
mod tests {
    use crate::adapters::wayland::tests::fixture::Fake;
    use cranky_config::domain::Paint;
    use cranky_primitives::geometry::Size;
    use cranky_render::layout_engine::domain::DisplayCommand;
    use wayland_protocols::xdg::xdg_output::zv1::client::zxdg_output_v1;

    /// A logical size the compositor reports becomes the size of its output and asks for a
    /// render, which resizes the bars that depend on it.
    #[test]
    fn a_logical_size_is_recorded_and_asks_for_a_render() {
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let mut state = fake.state(Paint::Composite);
            let (command_tx, mut command_rx) = tokio::sync::mpsc::channel(1);
            state.command_tx = command_tx;
            let mut info = fake.output_info(7, "DP-1");
            let xdg_output = fake.xdg_output(&info.output);
            info.xdg_output = Some(xdg_output.clone());
            state.outputs.push(info);
            let event = zxdg_output_v1::Event::LogicalSize {
                width: 1280,
                height: 720,
            };
            fake.deliver(&mut state, (&xdg_output, event));
            assert_eq!(state.outputs[0].extent.size(2), Some(Size::new(1280, 720)));
            assert!(matches!(
                command_rx.recv().await,
                Some(DisplayCommand::RequestRender)
            ));
        });
    }

    /// An event of another kind, a negative size, or an object no output owns changes nothing.
    #[test]
    fn other_events_and_strangers_change_nothing() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let mut info = fake.output_info(7, "DP-1");
        let owned = fake.xdg_output(&info.output);
        info.xdg_output = Some(owned.clone());
        state.outputs.push(info);
        let stranger = fake.xdg_output(&state.outputs[0].output.clone());
        let size = |width, height| zxdg_output_v1::Event::LogicalSize { width, height };
        fake.deliver(&mut state, (&owned, size(-1, 720)));
        fake.deliver(&mut state, (&owned, zxdg_output_v1::Event::Done));
        fake.deliver(&mut state, (&stranger, size(100, 100)));
        assert_eq!(state.outputs[0].extent.size(1), None);
    }
}
