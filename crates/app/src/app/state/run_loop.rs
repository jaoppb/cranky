//! The run loop's machinery: what wakes `CrankyApp::run`, how it waits for that, and the
//! handler each wakeup goes to.

use super::{AppError, CrankyApp};
use crate::app::commands::SystemCommand;
use cranky_config::domain::Config;
use cranky_control::domain::ControlRequest;
use cranky_events::signals::{HyprlandState, SignalHub};
use cranky_module_runtime::ports::{LayoutEvent, ModulePanic};
use cranky_primitives::MonitorId;
use cranky_primitives::geometry::Scale;
use cranky_render::layout_engine::domain::DisplayCommand;
use cranky_render::vdom::domain::UiCommand;
use cranky_wayland::ports::{DisplayServerError, DisplayServerPort};
use std::collections::HashMap;
use tokio::sync::watch;

/// What woke the run loop: one display event batch, the first of a run of queued commands or
/// layout events, or a signal that changed, with the value it changed to.
pub(super) enum Wakeup {
    /// The display server has events to dispatch, or failed waiting for them.
    DisplayEvents(Result<(), DisplayServerError>),
    Queued(Queued),
    Signal(SignalChange),
    /// A held show ran out of time.
    Deadline,
}

/// The first of a run of commands or layout events queued on one of the app's channels.
pub(super) enum Queued {
    Display(DisplayCommand),
    Layout(LayoutEvent),
    Interface(UiCommand),
    System(SystemCommand),
    Control(ControlRequest),
    Panic(ModulePanic),
}

/// A hub signal that changed, with the value it changed to.
pub(super) enum SignalChange {
    Config(Box<Config>),
    Hyprland(Box<HyprlandState>),
    MonitorScales,
}

/// The next system command or control socket request, a separate select to keep `next_queued`
/// under `cognitive_complexity`; a closed channel is no longer waited on,
/// and a missing control channel never resolves, so with no way left to hear from, neither does
/// this.
async fn next_system_or_control(
    system: &mut tokio::sync::mpsc::Receiver<SystemCommand>,
    control: &mut Option<tokio::sync::mpsc::Receiver<ControlRequest>>,
    panics: &mut Option<tokio::sync::mpsc::UnboundedReceiver<ModulePanic>>,
) -> Queued {
    tokio::select! {
        Some(command) = system.recv() => Queued::System(command),
        Some(request) = next_control_request(control) => Queued::Control(request),
        Some(panic) = next_panic(panics) => Queued::Panic(panic),
        else => std::future::pending().await,
    }
}

/// The next request on the control socket's channel; with no channel, or once it closes, this
/// never resolves.
async fn next_control_request(
    requests: &mut Option<tokio::sync::mpsc::Receiver<ControlRequest>>,
) -> Option<ControlRequest> {
    let receiver = requests.as_mut()?;
    receiver.recv().await
}

/// The next module task reported as panicked; with no channel, or once it closes, this never
/// resolves.
async fn next_panic(
    panics: &mut Option<tokio::sync::mpsc::UnboundedReceiver<ModulePanic>>,
) -> Option<ModulePanic> {
    let receiver = panics.as_mut()?;
    receiver.recv().await
}

/// Waits until `deadline`, for ever when there is none.
async fn wait_until(deadline: Option<std::time::Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline.into()).await,
        None => std::future::pending().await,
    }
}

/// The display server and the systray host the run loop drives.
pub(super) struct LoopPorts<D, S> {
    pub(super) display: D,
    pub(super) sni: S,
}

/// The receivers of the hub signals the run loop reacts to.
pub(super) struct SignalReceivers {
    config: watch::Receiver<Config>,
    hyprland: watch::Receiver<HyprlandState>,
    monitor_scales: watch::Receiver<HashMap<MonitorId, Scale>>,
}

impl SignalReceivers {
    /// Subscribes to the configuration, Hyprland and monitor-scale signals of `hub`, in that
    /// order.
    pub(super) fn new(hub: &SignalHub) -> Self {
        Self {
            config: hub.config_rx(),
            hyprland: hub.hyprland_rx(),
            monitor_scales: hub.monitor_scales_rx(),
        }
    }

    /// Waits for the next change of any of the three signals; a signal whose sender is gone is
    /// no longer waited on, and with all three gone this never resolves.
    async fn next_change(&mut self) -> SignalChange {
        tokio::select! {
            Ok(()) = self.config.changed() => {
                SignalChange::Config(Box::new(self.config.borrow().clone()))
            }
            Ok(()) = self.hyprland.changed() => {
                SignalChange::Hyprland(Box::new(self.hyprland.borrow().clone()))
            }
            Ok(()) = self.monitor_scales.changed() => SignalChange::MonitorScales,
            else => std::future::pending().await,
        }
    }
}

impl<
    R: cranky_module_runtime::ports::ModuleRegistryPort<F, LS, DS, US, Snd> + 'static,
    F: cranky_canvas::ports::canvas::CanvasFactory + 'static,
    LS: cranky_module_runtime::ports::LayoutEventSender + 'static,
    DS: cranky_render::layout_engine::domain::DisplayCommandSender + 'static,
    US: cranky_render::vdom::domain::UiCommandSender + 'static,
    Snd: cranky_module_runtime::ports::LayoutSender + 'static,
> CrankyApp<R, F, LS, DS, US, Snd>
{
    /// Waits for whichever comes first: display events, a queued command or layout event, or a
    /// signal change.
    pub(super) async fn next_wakeup(
        &mut self,
        display: &mut impl DisplayServerPort,
        signals: &mut SignalReceivers,
    ) -> Wakeup {
        let deadline = self.holds.next_deadline();
        tokio::select! {
            () = wait_until(deadline) => Wakeup::Deadline,
            res = display.wait_for_events() => Wakeup::DisplayEvents(res),
            queued = self.next_queued() => Wakeup::Queued(queued),
            change = signals.next_change() => Wakeup::Signal(change),
        }
    }

    /// Waits for the next command or layout event on any of the four channels, or a control socket
    /// request; a closed channel is no longer waited on, and with all of them closed this never resolves.
    async fn next_queued(&mut self) -> Queued {
        tokio::select! {
            Some(display_cmd) = self.display_rx.recv() => Queued::Display(display_cmd),
            Some(layout_event) = self.layout_rx.recv() => Queued::Layout(layout_event),
            Some(ui_cmd) = self.ui_rx.recv() => Queued::Interface(ui_cmd),
            queued = next_system_or_control(
                &mut self.system_rx,
                &mut self.control_rx,
                &mut self.panic_rx,
            ) => queued,
            else => std::future::pending().await,
        }
    }

    /// Hands what woke the run loop to its handler; fails only when the display server does.
    pub(super) async fn handle_wakeup(
        &mut self,
        wakeup: Wakeup,
        ports: &mut LoopPorts<impl DisplayServerPort, impl cranky_systray::ports::SniPort>,
    ) -> Result<(), AppError> {
        // Display events load and unload no module; anything else might have.
        let may_change_modules = !matches!(wakeup, Wakeup::DisplayEvents(_));
        match wakeup {
            Wakeup::DisplayEvents(res) => Self::dispatch_display_events(res, &mut ports.display)?,
            Wakeup::Queued(queued) => self.handle_queued(queued, ports).await,
            Wakeup::Signal(change) => self.handle_signal_change(change, &mut ports.display).await,
            Wakeup::Deadline => {}
        }
        self.advance_holds(&mut ports.display);
        if may_change_modules {
            self.publish_stats_view();
        }
        Ok(())
    }

    /// Hands a queued command or layout event, and those queued behind it, to its handler.
    async fn handle_queued(
        &mut self,
        queued: Queued,
        ports: &mut LoopPorts<impl DisplayServerPort, impl cranky_systray::ports::SniPort>,
    ) {
        let LoopPorts { display, sni } = ports;
        match queued {
            Queued::Display(display_cmd) => self.handle_display_commands(display_cmd, display),
            Queued::Layout(layout_event) => {
                self.handle_layout_events(layout_event, display).await;
            }
            Queued::Interface(ui_cmd) => {
                let deferred = self.handle_ui_commands(ui_cmd, sni).await;
                self.run_display_commands(deferred, display);
            }
            Queued::System(sys_cmd) => {
                self.handle_system_commands(sys_cmd, display);
                self.ensure_active_adapters().await;
            }
            Queued::Control(request) => self.handle_control_request(request, display),
            Queued::Panic(panic) => self.handle_module_panic(&panic),
        }
    }

    /// Hands a signal change to its handler; after a configuration reload, the adapters follow
    /// the signals the reloaded modules subscribe to.
    async fn handle_signal_change(
        &mut self,
        change: SignalChange,
        display: &mut impl DisplayServerPort,
    ) {
        match change {
            SignalChange::Config(new_config) => {
                self.handle_config_changed(*new_config);
                // The adapter makes its surfaces anew now, while every one is published hidden.
                let _ = display.dispatch_pending();
                let _ = display.flush();
                self.ensure_active_adapters().await;
            }
            SignalChange::Hyprland(state) => self.handle_hyprland_changed(&state, display),
            SignalChange::MonitorScales => self.handle_outputs_changed(display).await,
        }
    }

    /// Drops what a removed output left, then starts the content variants the outputs now live run
    /// and stops those none runs, with the adapters their modules subscribe to.
    pub(super) async fn handle_outputs_changed(&mut self, display: &mut impl DisplayServerPort) {
        self.prune_removed_monitors();
        if self.reconcile_variants() {
            self.ensure_active_adapters().await;
            let _ = display.render_all(&self.read_model, &self.layout_senders);
        }
    }

    /// Dispatches the events the display server woke the loop for, unless waiting for them
    /// failed.
    fn dispatch_display_events(
        res: Result<(), DisplayServerError>,
        display: &mut impl DisplayServerPort,
    ) -> Result<(), AppError> {
        res.map_err(|error| AppError::Internal {
            message: error.to_string(),
        })?;
        display
            .dispatch_pending()
            .map_err(|error| AppError::Internal {
                message: error.to_string(),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::SignalReceivers;
    use cranky_config::domain::Config;
    use cranky_events::signals::SignalHub;

    /// With every signal sender gone, waiting for a signal change never resolves (rather than
    /// panicking on a `select!` with every branch disabled), so the run loop keeps waiting on
    /// its other wakeups.
    #[test]
    fn test_signal_receivers_wait_forever_once_the_hub_is_gone() {
        cranky_test_utils::block_on(async {
            let hub = SignalHub::new(Config::default());
            let mut signals = SignalReceivers::new(&hub);
            drop(hub);

            let change = futures_util::FutureExt::now_or_never(signals.next_change());
            assert!(change.is_none());
        });
    }
}
