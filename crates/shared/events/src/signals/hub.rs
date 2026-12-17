//! The `SignalHub`, the map types it broadcasts, the kinds of signal a module can subscribe to, and
//! the streams that turn those kinds into something a module actor can await.

use std::collections::{HashMap, HashSet};

use cranky_time::{Clock, LocalTime};
use futures_util::StreamExt;
use futures_util::stream::{BoxStream, SelectAll};
use std::sync::Mutex;
use tokio::sync::{mpsc, watch};
use tokio_stream::wrappers::WatchStream;

use crate::core::PointerRouter;
use crate::state::battery::BatteryState;
use crate::state::brightness::{BrightnessRequest, BrightnessState};
use crate::state::metrics::MetricsState;
use crate::state::mpris::MprisState;
use crate::state::systray::SystrayState;
use cranky_config::domain::Config;
use cranky_dbus::domain::DBusState;
use cranky_primitives::geometry::Scale;
use cranky_primitives::{ChildSizesMap, ModuleId, ModuleSite, MonitorId};

use super::bar_state::BarStatesMap;
use super::demand::{Demand, PositionWatch, ProcessWatch};
use super::hyprland::HyprlandState;

pub(crate) type ModuleSizesMap = HashMap<MonitorId, ChildSizesMap>;
pub(crate) type MonitorScalesMap = HashMap<MonitorId, Scale>;
/// Terminal lazy-spawn failures, keyed by embedding site — module-not-found,
/// `init()` failure, or a cycle.
///
/// Broadcast the same way `module_sizes` is: every module actor reads the
/// whole map and filters to its own children, so a fix (hot reload clearing
/// an entry) wakes the render loop exactly like a size change does.
pub(crate) type ModuleErrorsMap = HashMap<ModuleSite, String>;

/// Holds one `watch` channel per state source plus the pointer router; adapters write to the senders, and module actors wake on the receivers of the signals they subscribe to.
#[derive(Debug)]
pub struct SignalHub {
    config: (watch::Sender<Config>, watch::Receiver<Config>),
    hyprland: (watch::Sender<HyprlandState>, watch::Receiver<HyprlandState>),
    time: (watch::Sender<LocalTime>, watch::Receiver<LocalTime>),
    dbus: (watch::Sender<DBusState>, watch::Receiver<DBusState>),
    systray: (watch::Sender<SystrayState>, watch::Receiver<SystrayState>),
    metrics: (watch::Sender<MetricsState>, watch::Receiver<MetricsState>),
    process_demand: Demand,
    position_demand: Demand,
    pointer: PointerRouter,
    mpris: (watch::Sender<MprisState>, watch::Receiver<MprisState>),
    battery: (watch::Sender<BatteryState>, watch::Receiver<BatteryState>),
    brightness: (
        watch::Sender<BrightnessState>,
        watch::Receiver<BrightnessState>,
    ),
    brightness_requests: BrightnessRequests,
    module_sizes: (
        watch::Sender<ModuleSizesMap>,
        watch::Receiver<ModuleSizesMap>,
    ),
    monitor_scales: (
        watch::Sender<MonitorScalesMap>,
        watch::Receiver<MonitorScalesMap>,
    ),
    module_errors: (
        watch::Sender<ModuleErrorsMap>,
        watch::Receiver<ModuleErrorsMap>,
    ),
    bars: (watch::Sender<BarStatesMap>, watch::Receiver<BarStatesMap>),
}

impl SignalHub {
    /// Builds the hub with `initial_config`, the current local time and empty state for every other source.
    #[must_use]
    pub fn new(initial_config: Config) -> Self {
        Self {
            // The state sources adapters publish and module scripts subscribe to.
            config: watch::channel(initial_config),
            hyprland: watch::channel(HyprlandState::new(
                std::collections::BTreeMap::new(),
                std::collections::BTreeMap::new(),
                None,
            )),
            time: watch::channel(Clock::new().now()),
            dbus: watch::channel(DBusState::default()),
            systray: watch::channel(SystrayState::default()),
            metrics: watch::channel(MetricsState::default()),
            process_demand: Demand::new(),
            position_demand: Demand::new(),
            mpris: watch::channel(MprisState::default()),
            battery: watch::channel(BatteryState::default()),
            brightness: watch::channel(BrightnessState::default()),
            brightness_requests: BrightnessRequests::new(),
            // Pointer interactions, each routed to the module it is for.
            pointer: PointerRouter::default(),
            // What module actors and the Wayland side report to each other, per monitor and site.
            module_sizes: watch::channel(HashMap::new()),
            monitor_scales: watch::channel(HashMap::new()),
            module_errors: watch::channel(HashMap::new()),
            // What the bars are doing, per bar and output; empty until the app seeds it.
            bars: watch::channel(HashMap::new()),
        }
    }

    /// A sender that replaces the state of every placed bar.
    #[must_use]
    pub fn bars_tx(&self) -> watch::Sender<BarStatesMap> {
        self.bars.0.clone()
    }

    /// A receiver that follows the state of every placed bar.
    #[must_use]
    pub fn bars_rx(&self) -> watch::Receiver<BarStatesMap> {
        self.bars.1.clone()
    }

    /// A sender that replaces the table of errors the modules reported.
    #[must_use]
    pub fn module_errors_tx(&self) -> watch::Sender<ModuleErrorsMap> {
        self.module_errors.0.clone()
    }

    /// A receiver that follows the table of errors the modules reported.
    #[must_use]
    pub fn module_errors_rx(&self) -> watch::Receiver<ModuleErrorsMap> {
        self.module_errors.1.clone()
    }

    /// A sender that replaces the scale of each monitor.
    #[must_use]
    pub fn monitor_scales_tx(&self) -> watch::Sender<MonitorScalesMap> {
        self.monitor_scales.0.clone()
    }

    /// A receiver for the scale of every monitor Wayland has announced; its keys are the monitors surfaces can be created on.
    #[must_use]
    pub fn monitor_scales_rx(&self) -> watch::Receiver<MonitorScalesMap> {
        self.monitor_scales.1.clone()
    }

    /// A sender that replaces the sizes the modules reported.
    #[must_use]
    pub fn module_sizes_tx(&self) -> watch::Sender<ModuleSizesMap> {
        self.module_sizes.0.clone()
    }

    /// A receiver that follows the sizes the modules reported.
    #[must_use]
    pub fn module_sizes_rx(&self) -> watch::Receiver<ModuleSizesMap> {
        self.module_sizes.1.clone()
    }

    /// A sender that replaces the state of the media players.
    #[must_use]
    pub fn mpris_tx(&self) -> watch::Sender<MprisState> {
        self.mpris.0.clone()
    }

    /// A receiver that follows the state of the media players.
    #[must_use]
    pub fn mpris_rx(&self) -> watch::Receiver<MprisState> {
        self.mpris.1.clone()
    }

    /// A sender that replaces the state of the batteries.
    #[must_use]
    pub fn battery_tx(&self) -> watch::Sender<BatteryState> {
        self.battery.0.clone()
    }

    /// A receiver that follows the state of the batteries.
    #[must_use]
    pub fn battery_rx(&self) -> watch::Receiver<BatteryState> {
        self.battery.1.clone()
    }

    /// A sender that replaces the brightness of the monitors.
    #[must_use]
    pub fn brightness_tx(&self) -> watch::Sender<BrightnessState> {
        self.brightness.0.clone()
    }

    /// A receiver that follows the brightness of the monitors.
    #[must_use]
    pub fn brightness_rx(&self) -> watch::Receiver<BrightnessState> {
        self.brightness.1.clone()
    }

    /// Asks the brightness adapter to change the brightness of a monitor; the request is dropped
    /// when no adapter is listening.
    pub fn request_brightness(&self, request: BrightnessRequest) {
        let _ = self.brightness_requests.sender.send(request);
    }

    /// The requests to change the brightness, for the adapter that carries them out; only the
    /// first caller gets them.
    #[must_use]
    pub fn take_brightness_requests(&self) -> Option<mpsc::UnboundedReceiver<BrightnessRequest>> {
        self.brightness_requests
            .receiver
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    /// Records that `module` watches the top processes, or no longer does; the metrics sampler
    /// lists processes only while some module watches them.
    pub fn watch_processes(&self, module: ModuleId, watching: ProcessWatch) {
        match watching {
            ProcessWatch::Start => self.process_demand.start(module),
            ProcessWatch::Stop => self.process_demand.stop(module),
        }
    }

    /// A receiver of the modules watching the top processes, empty while none does.
    #[must_use]
    pub fn process_watchers_rx(&self) -> watch::Receiver<HashSet<ModuleId>> {
        self.process_demand.subscribe()
    }

    /// Records that `module` wants the playback positions of the media players polled, or no
    /// longer does; the MPRIS adapter polls them only while some module wants them.
    pub fn watch_positions(&self, module: ModuleId, watching: PositionWatch) {
        match watching {
            PositionWatch::Start => self.position_demand.start(module),
            PositionWatch::Stop => self.position_demand.stop(module),
        }
    }

    /// A receiver of the modules wanting playback positions, empty while none does.
    #[must_use]
    pub fn position_watchers_rx(&self) -> watch::Receiver<HashSet<ModuleId>> {
        self.position_demand.subscribe()
    }

    /// A sender that replaces the configuration.
    #[must_use]
    pub fn config_tx(&self) -> watch::Sender<Config> {
        self.config.0.clone()
    }

    /// A receiver that follows the configuration.
    #[must_use]
    pub fn config_rx(&self) -> watch::Receiver<Config> {
        self.config.1.clone()
    }

    /// A sender that replaces the state of Hyprland's workspaces and monitors.
    #[must_use]
    pub fn hyprland_tx(&self) -> watch::Sender<HyprlandState> {
        self.hyprland.0.clone()
    }

    /// A receiver that follows the state of Hyprland's workspaces and monitors.
    #[must_use]
    pub fn hyprland_rx(&self) -> watch::Receiver<HyprlandState> {
        self.hyprland.1.clone()
    }

    /// A sender that replaces the local time.
    #[must_use]
    pub fn time_tx(&self) -> watch::Sender<LocalTime> {
        self.time.0.clone()
    }

    /// A receiver that follows the local time.
    #[must_use]
    pub fn time_rx(&self) -> watch::Receiver<LocalTime> {
        self.time.1.clone()
    }

    /// A sender that replaces the `DBus` state.
    #[must_use]
    pub fn dbus_tx(&self) -> watch::Sender<DBusState> {
        self.dbus.0.clone()
    }

    /// A receiver that follows the `DBus` state.
    #[must_use]
    pub fn dbus_rx(&self) -> watch::Receiver<DBusState> {
        self.dbus.1.clone()
    }

    /// A sender that replaces the state of the system tray.
    #[must_use]
    pub fn systray_tx(&self) -> watch::Sender<SystrayState> {
        self.systray.0.clone()
    }

    /// A receiver for the tray items, which the scripting engines read into `signals.systray`.
    #[must_use]
    pub fn systray_rx(&self) -> watch::Receiver<SystrayState> {
        self.systray.1.clone()
    }

    /// A sender that replaces the system metrics.
    #[must_use]
    pub fn metrics_tx(&self) -> watch::Sender<MetricsState> {
        self.metrics.0.clone()
    }

    /// A receiver that follows the system metrics.
    #[must_use]
    pub fn metrics_rx(&self) -> watch::Receiver<MetricsState> {
        self.metrics.1.clone()
    }

    /// The router that hands pointer events to the modules that subscribed to them.
    #[must_use]
    pub const fn pointer_router(&self) -> &PointerRouter {
        &self.pointer
    }
}

/// A state source a module can subscribe to in its `metadata()`; the module re-renders only when
/// one of its sources changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SignalKind {
    /// The local clock.
    Time,
    /// Hyprland workspaces, monitors and focus.
    Hyprland,
    /// Properties and signals from the `DBus` subscriptions scripts declare.
    DBus,
    /// Status notifier (tray) items.
    Systray,
    /// System metrics such as CPU, memory and disks.
    Metrics,
    /// Media players over MPRIS.
    Mpris,
    /// The batteries of the machine, over `UPower`.
    Battery,
    /// The brightness of the monitors that have a backlight.
    Brightness,
    /// Whether each bar is shown or hidden, per output; wakes on every change, whoever made it.
    Bars,
}

/// The channel that carries the brightness requests from modules to the adapter, whose receiver
/// is taken once.
#[derive(Debug)]
struct BrightnessRequests {
    sender: mpsc::UnboundedSender<BrightnessRequest>,
    receiver: Mutex<Option<mpsc::UnboundedReceiver<BrightnessRequest>>>,
}

impl BrightnessRequests {
    fn new() -> Self {
        let (sender, receiver) = mpsc::unbounded_channel();
        Self {
            sender,
            receiver: Mutex::new(Some(receiver)),
        }
    }
}

/// A stream that yields `kind` for the current value of `receiver` and for each change after it.
fn changes_of<T>(receiver: watch::Receiver<T>, kind: SignalKind) -> BoxStream<'static, SignalKind>
where
    T: Clone + Send + Sync + 'static,
{
    WatchStream::new(receiver).map(move |_| kind).boxed()
}

impl SignalHub {
    pub(crate) fn signal_to_stream(&self, kind: SignalKind) -> BoxStream<'static, SignalKind> {
        match kind {
            SignalKind::Time => changes_of(self.time_rx(), kind),
            SignalKind::Hyprland => changes_of(self.hyprland_rx(), kind),
            SignalKind::Systray => changes_of(self.systray_rx(), kind),
            SignalKind::Metrics => changes_of(self.metrics_rx(), kind),
            SignalKind::Mpris => changes_of(self.mpris_rx(), kind),
            SignalKind::Battery => changes_of(self.battery_rx(), kind),
            SignalKind::Brightness => changes_of(self.brightness_rx(), kind),
            SignalKind::DBus => changes_of(self.dbus_rx(), kind),
            SignalKind::Bars => changes_of(self.bars_rx(), kind),
        }
    }

    /// One stream that yields the kind of each signal in `subs` whenever its state changes.
    pub fn subscribe_streams(
        &self,
        subs: &[SignalKind],
    ) -> SelectAll<BoxStream<'static, SignalKind>> {
        let mut seen = HashSet::new();
        subs.iter()
            .filter(|kind| seen.insert(**kind))
            .map(|kind| self.signal_to_stream(*kind))
            .collect()
    }
}
