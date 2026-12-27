//! The `SignalHub` and the map types it broadcasts.

use std::collections::{HashMap, HashSet};

use cranky_time::{Clock, LocalTime};
use std::sync::Mutex;
use tokio::sync::{mpsc, watch};

use crate::core::PointerRouter;
use crate::state::audio::{AudioRequest, AudioState};
use crate::state::battery::BatteryState;
use crate::state::brightness::{BrightnessRequest, BrightnessState};
use crate::state::metrics::MetricsState;
use crate::state::mpris::MprisState;
use crate::state::notification_command::NotificationOrder;
use crate::state::notifications::{NotificationRequest, NotificationsState};
use crate::state::systray::SystrayState;
use cranky_config::domain::Config;
use cranky_dbus::domain::DBusState;
use cranky_primitives::geometry::Scale;
use cranky_primitives::{ChildSizesMap, ModuleId, ModuleSite, MonitorId};

use super::bar_state::{BarStatesMap, SurfaceSizesMap};
use super::demand::{Demand, PositionWatch, ProcessWatch};
use super::hyprland::HyprlandState;
use super::notification_channels::NotificationChannels;
use super::requests::{AudioRequestLender, RequestLender, Requests};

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
    audio: (watch::Sender<AudioState>, watch::Receiver<AudioState>),
    audio_requests: Requests<AudioRequest>,
    notifications: NotificationChannels,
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
    pub(super) bars: (watch::Sender<BarStatesMap>, watch::Receiver<BarStatesMap>),
    pub(super) surface_sizes: (
        watch::Sender<SurfaceSizesMap>,
        watch::Receiver<SurfaceSizesMap>,
    ),
}

impl SignalHub {
    /// Builds the hub with `initial_config`, the current local time and empty state for every other source.
    #[must_use]
    pub fn new(initial_config: Config) -> Self {
        Self {
            // The state sources adapters publish and module scripts subscribe to.
            config: watch::channel(initial_config),
            hyprland: watch::channel(empty_hyprland()),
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
            audio: watch::channel(AudioState::default()),
            audio_requests: Requests::new("audio"),
            notifications: NotificationChannels::new(),
            // Pointer interactions, each routed to the module it is for.
            pointer: PointerRouter::default(),
            // What module actors and the Wayland side report to each other, per monitor and site.
            module_sizes: watch::channel(HashMap::new()),
            monitor_scales: watch::channel(HashMap::new()),
            module_errors: watch::channel(HashMap::new()),
            // What the bars are doing, per bar and output; empty until the app seeds it.
            bars: watch::channel(HashMap::new()),
            surface_sizes: watch::channel(HashMap::new()),
        }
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

    /// A sender that replaces the state of the default audio devices.
    #[must_use]
    pub fn audio_tx(&self) -> watch::Sender<AudioState> {
        self.audio.0.clone()
    }

    /// A receiver that follows the state of the default audio devices.
    #[must_use]
    pub fn audio_rx(&self) -> watch::Receiver<AudioState> {
        self.audio.1.clone()
    }

    /// Asks the audio service to change a default device; the request is dropped, with a debug
    /// log, unless a service holds the requests.
    pub fn request_audio(&self, request: AudioRequest) {
        self.audio_requests.send(request);
    }

    /// The way to borrow the audio requests, for the service that carries them out.
    #[must_use]
    pub fn audio_requests(&self) -> AudioRequestLender {
        self.audio_requests.lender()
    }

    /// A sender that replaces the state of the notifications.
    #[must_use]
    pub fn notifications_tx(&self) -> watch::Sender<NotificationsState> {
        self.notifications.state.0.clone()
    }

    /// A receiver that follows the state of the notifications.
    #[must_use]
    pub fn notifications_rx(&self) -> watch::Receiver<NotificationsState> {
        self.notifications.state.1.clone()
    }

    /// Asks the notification service to act on its list; the request is dropped, with a debug
    /// log, unless a service holds the requests.
    pub fn request_notifications(&self, request: NotificationRequest) {
        self.notifications.requests.send(request);
    }

    /// The way to borrow the notification requests, for the service that carries them out.
    #[must_use]
    pub fn notification_requests(&self) -> RequestLender<NotificationRequest> {
        self.notifications.requests.lender()
    }

    /// Asks the notification service to do something and answer. With no service holding the
    /// orders it is dropped, which closes its answer channel.
    pub fn order_notifications(&self, order: NotificationOrder) {
        self.notifications.orders.send(order);
    }

    /// The way to borrow the notification orders, for the service that answers them.
    #[must_use]
    pub fn notification_orders(&self) -> RequestLender<NotificationOrder> {
        self.notifications.orders.lender()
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

/// Hyprland before it has been read: no workspace, no monitor and no focus.
const fn empty_hyprland() -> HyprlandState {
    HyprlandState::new(
        std::collections::BTreeMap::new(),
        std::collections::BTreeMap::new(),
        None,
    )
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
