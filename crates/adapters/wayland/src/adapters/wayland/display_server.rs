use super::activation::request_token;
use super::adapter::{WaylandAdapter, connection_failed};
use super::bar_slide::SlideClock;
use super::command::SurfaceCommand;
use super::cursor::request_cursor;
use super::floating_surface::{hide_floating, show_floating};
use super::render::render_outputs;
use super::surface_handler::handle_cmd;
use crate::ports::{AppReadModel, DisplayServerError, DisplayServerPort, SurfaceWait};
use async_trait::async_trait;
use cranky_events::signals::BarSite;
use cranky_events::state::notifications::ActivationToken;
use cranky_module_runtime::ports::LayoutSender;
use cranky_primitives::ModuleId;
use cranky_render::layout_engine::domain::{CursorRequest, FloatingKind};
use std::collections::HashMap;
use std::time::Instant;
use tokio::io::Interest;
use tokio::net::UnixStream;
use tokio::sync::oneshot;
use wayland_client::backend::{ReadEventsGuard, WaylandError};

#[async_trait]
impl DisplayServerPort for WaylandAdapter {
    async fn wait_for_events(&mut self) -> Result<(), DisplayServerError> {
        let mut read_guard = self.event_queue.prepare_read();
        let deadline = self.state.next_slide_deadline();
        if let Some(r_guard) = read_guard.take() {
            tokio::select! {
                () = wait_until(deadline) => {}
                result = self.socket.readable() => {
                    if result.is_ok() {
                        read_events(&self.socket, r_guard)?;
                    }
                }
                Some(()) = self.notify_rx.recv() => {
                    drop(r_guard);
                    return self.apply_pending_surfaces();
                }
            }
        }
        Ok(())
    }

    fn dispatch_pending(&mut self) -> Result<(), DisplayServerError> {
        self.recreate_bars_on_config_change();
        self.state.expire_slides(Instant::now());
        self.event_queue
            .dispatch_pending(&mut self.state)
            .map_err(|error| connection_failed(&error))?;
        self.create_bars_or_defer();
        self.apply_bar_states_if_changed()
    }

    fn flush(&mut self) -> Result<(), DisplayServerError> {
        let _ = self.connection.flush();
        Ok(())
    }

    fn render_all<Snd: LayoutSender + 'static>(
        &mut self,
        read_model: &AppReadModel,
        layout_senders: &HashMap<ModuleId, Snd>,
    ) -> Result<(), DisplayServerError> {
        render_outputs(&mut self.state, (read_model, layout_senders));
        // Without a bar nothing was rendered, and nothing is flushed.
        if !self.state.bars.is_empty() {
            let _ = self.connection.flush();
        }
        Ok(())
    }

    fn waiting_surfaces(&self) -> Vec<SurfaceWait> {
        self.state.waiting_bars()
    }

    fn release_surfaces(&mut self, sites: &[BarSite]) -> Result<(), DisplayServerError> {
        // The frames queued before the release are of the size being released.
        self.apply_pending_surfaces()?;
        let queue_handle = self.event_queue.handle();
        let clock = SlideClock::new(Instant::now(), &queue_handle);
        for site in sites {
            self.state.release_site_wait(site, &clock);
        }
        let _ = self.connection.flush();
        Ok(())
    }

    fn show_floating_surface(
        &mut self,
        floating: cranky_render::layout_engine::domain::ShowFloating,
    ) -> Result<(), DisplayServerError> {
        let Some(floating) = self.state.keep_for_debut(floating) else {
            return Ok(());
        };
        let queue_handle = self.event_queue.handle();
        show_floating(&mut self.state, &queue_handle, floating)
    }

    fn hide_floating_surface(&mut self, kind: &FloatingKind) -> Result<(), DisplayServerError> {
        hide_floating(&mut self.state, kind);
        Ok(())
    }

    fn request_activation_token(&mut self) -> oneshot::Receiver<ActivationToken> {
        let answered = request_token(&self.state, &self.event_queue.handle());
        let _ = self.connection.flush();
        answered
    }

    fn set_cursor(&mut self, request: &CursorRequest) -> Result<(), DisplayServerError> {
        request_cursor(&mut self.state, request);
        self.connection
            .flush()
            .map_err(|error| DisplayServerError::ConnectionFailed {
                reason: error.to_string(),
            })
    }
}

/// Waits until `deadline`, for ever when there is none.
async fn wait_until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline.into()).await,
        None => std::future::pending().await,
    }
}

/// Reads the events waiting on `socket` into the queue `read_guard` was
/// prepared for.
fn read_events(socket: &UnixStream, read_guard: ReadEventsGuard) -> Result<(), DisplayServerError> {
    // The outer `Err` is only ever `WouldBlock`: `try_io` clears the
    // readiness and the next call waits again. A real failure travels
    // as the inner `Err`.
    let read = socket.try_io(Interest::READABLE, || match read_guard.read() {
        Ok(_) => Ok(Ok(())),
        Err(WaylandError::Io(error)) if error.kind() == std::io::ErrorKind::WouldBlock => {
            Err(error)
        }
        Err(error) => Ok(Err(error)),
    });
    if let Ok(Err(error)) = read {
        return Err(connection_failed(&error));
    }
    Ok(())
}

impl WaylandAdapter {
    /// Applies every surface command queued since the last wake, the latest
    /// per module and monitor.
    fn apply_pending_surfaces(&mut self) -> Result<(), DisplayServerError> {
        let cmds: Vec<SurfaceCommand> = {
            let mut map = self
                .pending_surfaces
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            map.drain().map(|(_, cmd)| cmd).collect()
        };
        let queue_handle = self.event_queue.handle();
        for cmd in cmds {
            handle_cmd(&mut self.state, &queue_handle, &cmd)?;
        }
        Ok(())
    }

    /// Rebuilds every bar when the config changed since the last look.
    fn recreate_bars_on_config_change(&mut self) {
        let Ok(true) = self.config_rx.has_changed() else {
            return;
        };
        let _ = self.config_rx.borrow_and_update();
        tracing::debug!("WaylandAdapter detected config change, recreating bars...");
        self.recreate_bars();
    }

    /// Maps or unmaps the bars when the published bar states changed since the last look, after
    /// taking the frames already queued: a surface is shown once its modules submitted them.
    fn apply_bar_states_if_changed(&mut self) -> Result<(), DisplayServerError> {
        let Ok(true) = self.state.bars_rx.has_changed() else {
            return Ok(());
        };
        self.apply_pending_surfaces()?;
        let states = self.state.bars_rx.borrow_and_update().clone();
        let queue_handle = self.event_queue.handle();
        self.state.apply_bar_states(&states, &queue_handle);
        Ok(())
    }

    /// Drops every bar and pointer route, then creates every bar of the new config on each output
    /// that accepts it.
    fn recreate_bars(&mut self) {
        self.state.destroy_all_bars();
        self.state.surface_to_id.clear();
        self.create_bars_or_defer();
        // The states still say what the old surfaces did; the app publishes each new one as
        // hidden and shows it once its new content is measured.
        self.state.hide_new_bars();
    }

    /// Creates the bars the outputs are missing, or logs why they have to wait.
    fn create_bars_or_defer(&mut self) {
        let Err(error) = self.state.create_bars(&self.event_queue.handle()) else {
            return;
        };
        tracing::debug!("Deferred bar creation: {}", error);
    }
}

#[cfg(test)]
mod tests {
    use crate::adapters::wayland::adapter::{WaylandAdapter, readiness_socket};
    use crate::adapters::wayland::command::SurfaceCommand;
    use crate::adapters::wayland::state::WaylandState;
    use crate::adapters::wayland::surface_handler::handle_cmd;
    use crate::adapters::wayland::tests::fixture::{Fake, solid};
    use crate::ports::DisplayServerPort;
    use cranky_config::domain::{BarConfig, BarSize, BarsConfig, Config, Paint, Visibility};
    use cranky_events::core::SurfaceKind;
    use cranky_events::signals::{BarSite, BarState, BarStatesMap};
    use cranky_module_runtime::ports::SurfaceParent;
    use cranky_primitives::geometry::Position;
    use cranky_primitives::render::{ModuleFrame, PlacedBuffer};
    use cranky_primitives::{BarName, ModuleId, MonitorId};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1;

    /// An adapter over `state` on the fixture's connection.
    fn adapter_over(fake: &Fake, state: WaylandState) -> WaylandAdapter {
        let config_rx = state.hub.config_rx();
        let connection = fake.connection().clone();
        let (_notify_tx, notify_rx) = tokio::sync::mpsc::channel(1);
        WaylandAdapter {
            socket: readiness_socket(&connection).expect("socket"),
            event_queue: connection.new_event_queue(),
            connection,
            state,
            pending_surfaces: Arc::new(Mutex::new(HashMap::new())),
            notify_rx,
            config_rx,
        }
    }

    fn bar_outputs(adapter: &WaylandAdapter) -> Vec<(&str, u32)> {
        adapter
            .state
            .bars
            .iter()
            .map(|bar| (bar.output_name.as_str(), bar.height))
            .collect()
    }

    /// A config change drops every bar and every pointer route, then builds
    /// a bar of the new height for each output.
    #[test]
    fn config_change_recreates_every_bar() {
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let mut state = fake.state(Paint::Composite);
            state.outputs.push(fake.output_info(7, "DP-1"));
            let old = fake.bar("DP-1", 1);
            let old_layer = old.layer_surface.clone();
            let route = (ModuleId::new(1), MonitorId::new("DP-1"), SurfaceKind::Bar);
            state.surface_to_id.insert(old.surface.clone(), route);
            state.bars.push(old);
            let config_tx = state.hub.config_tx();
            let mut adapter = adapter_over(&fake, state);
            let bars = BarsConfig::new(vec![BarConfig::default().with_size(BarSize::Pixels(40))]);
            config_tx
                .send(Config::default().with_bars(bars))
                .expect("config");

            adapter.dispatch_pending().expect("dispatched");

            assert_eq!(bar_outputs(&adapter), vec![("DP-1", 40)]);
            assert_ne!(adapter.state.bars[0].layer_surface, old_layer);
            assert!(adapter.state.surface_to_id.is_empty());
        });
    }

    /// A config change that sets `paint = "subsurface"` rebuilds the bar, on a
    /// new layer surface, giving each module a subsurface.
    #[test]
    fn config_change_to_subsurface_rebuilds_the_bar_with_subsurfaces() {
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let adapter = reloaded_and_painted(&fake, Paint::Subsurface);
            let children = &adapter.state.bars[0].canvas.children;
            assert!(children.surfaces_map().contains_key(&ModuleId::new(2)));
        });
    }

    /// A config change that sets `paint = "composite"` rebuilds the bar, on a
    /// new layer surface, holding each module as a layer of its buffer.
    #[test]
    fn config_change_to_composite_rebuilds_the_bar_with_layers() {
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let adapter = reloaded_and_painted(&fake, Paint::Composite);
            let children = &adapter.state.bars[0].canvas.children;
            assert!(children.subsurfaces().is_none());
            let layer = children.composite_layers().get(ModuleId::new(2));
            assert!(layer.is_some());
        });
    }

    /// [`reloaded_to`], the rebuilt bar then configured and given the frames of
    /// its root and of module 2.
    fn reloaded_and_painted(fake: &Fake, paint: Paint) -> WaylandAdapter {
        let (mut adapter, old_layer) = reloaded_to(fake, paint);
        let bar = &mut adapter.state.bars[0];
        assert_ne!(bar.layer_surface, old_layer);
        assert_eq!(bar.canvas.children.paint(), paint);
        assert_eq!(bar.visibility, Visibility::Hidden, "the app shows it");
        bar.visibility = Visibility::Shown;
        bar.configure.mark_configured();
        show_root_and_module(fake, &mut adapter.state);
        adapter
    }

    /// An adapter whose bar, painting the other way, was rebuilt by a reload to `paint`, with the
    /// layer surface the bar had before.
    fn reloaded_to(fake: &Fake, paint: Paint) -> (WaylandAdapter, ZwlrLayerSurfaceV1) {
        let mut state = fake.state(paint);
        state.outputs.push(fake.output_info(7, "DP-1"));
        let old = match paint {
            Paint::Subsurface => fake.composite_bar("DP-1", 1),
            Paint::Composite => fake.bar("DP-1", 1),
        };
        let old_layer = old.layer_surface.clone();
        state.bars.push(old);
        let config_tx = state.hub.config_tx();
        let mut adapter = adapter_over(fake, state);
        let bars = BarsConfig::new(vec![BarConfig::default().with_paint(paint)]);
        config_tx
            .send(Config::default().with_bars(bars))
            .expect("config");
        adapter.dispatch_pending().expect("dispatched");
        (adapter, old_layer)
    }

    /// Gives the bar on DP-1 a root frame and then module 2's.
    fn show_root_and_module(fake: &Fake, state: &mut WaylandState) {
        let frames = [(1, None, 8), (2, Some(SurfaceParent::Bar), 2)];
        for (module, parent, width) in frames {
            let buffer = PlacedBuffer::new(Position::new(0, 0), solid(width, 2, [9; 4]));
            let frame = ModuleFrame::new(ModuleId::new(module), MonitorId::new("DP-1"), buffer);
            let command = SurfaceCommand::new(frame, parent);
            handle_cmd(state, &fake.queue_handle, &command).expect("handled");
        }
    }

    /// A reload recreates every surface hidden, whatever the states said of the old one, and the
    /// queued frames are taken before a surface is shown.
    #[test]
    fn a_surface_is_mapped_only_once_the_states_show_it() {
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let mut state = fake.state(Paint::Composite);
            state.outputs.push(fake.output_info(7, "DP-1"));
            let bars_tx = state.hub.bars_tx();
            let mut adapter = adapter_over(&fake, state);
            adapter.dispatch_pending().expect("created");
            assert_eq!(adapter.state.bars[0].visibility, Visibility::Hidden);

            let frame = ModuleFrame::new(
                ModuleId::new(1),
                MonitorId::new("DP-1"),
                PlacedBuffer::new(Position::new(0, 0), solid(8, 2, [9; 4])),
            );
            let queued = SurfaceCommand::new(frame, None);
            let key = (ModuleId::new(1), MonitorId::new("DP-1"));
            adapter.pending_surfaces.lock().unwrap().insert(key, queued);
            let site = BarSite::new(BarName::main(), MonitorId::new("DP-1"));
            let shown = BarState::new(Visibility::Shown);
            bars_tx
                .send(BarStatesMap::from([(site, shown)]))
                .expect("states");
            adapter.dispatch_pending().expect("shown");

            assert!(adapter.pending_surfaces.lock().unwrap().is_empty());
            assert!(adapter.state.bars[0].held.contains_key(&ModuleId::new(1)));
        });
    }

    /// Each named output without a bar gets one; an unnamed one waits, and a
    /// bar that cannot be created yet is deferred without failing.
    #[test]
    fn outputs_without_bars_get_one_once_named() {
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let mut state = fake.state(Paint::Composite);
            state.outputs.push(fake.output_info(7, "DP-1"));
            state.outputs.push(fake.output_info(8, ""));
            let mut adapter = adapter_over(&fake, state);
            adapter.dispatch_pending().expect("dispatched");
            assert_eq!(bar_outputs(&adapter), vec![("DP-1", 30)]);

            let mut state = fake.state(Paint::Composite);
            state.compositor = None;
            state.outputs.push(fake.output_info(9, "HDMI-A-1"));
            let mut deferred = adapter_over(&fake, state);
            deferred.dispatch_pending().expect("deferred, not failed");
            assert!(deferred.state.bars.is_empty());
        });
    }
}
