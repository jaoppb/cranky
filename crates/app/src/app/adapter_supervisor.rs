use cranky_config::domain::MetricsConfig;
use cranky_dbus::ports::DbusConnectionPort;
use cranky_env::domain::AppEnvironment;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::audio::AudioState;
use cranky_metrics::adapters::{DiskMonitor, SysinfoAdapter};
use cranky_mpris::adapters::zbus::MprisRequests;
use cranky_workspaces::adapters::hyprland::HyprlandAdapter;
use std::collections::HashSet;
use std::sync::Arc;
use tracing::Instrument;

/// Starts secondary adapters (Mpris, Battery, Brightness, Audio, Metrics, Hyprland, Time) on demand
/// instead of only once at boot, so a module spawned mid-session gets its
/// signal source without a restart.
///
/// `Systray`, `SystrayMenu` and `DBus` are not covered: the `DBus` connection itself is
/// established once at boot and stays fatal if it fails (decision 3), and
/// on-demand Systray needs a live handle shared with the run loop's own
/// `trigger_action` path, which `ensure` alone can't provide without a
/// larger ownership change — see `SPEC.md`'s Phase 3 write-up.
pub(super) struct AdapterSupervisor {
    hub: Arc<SignalHub>,
    app_env: Arc<AppEnvironment>,
    /// The `[metrics]` table of the configuration the hub holds when the
    /// supervisor is built, which at boot is the initial configuration.
    metrics_config: MetricsConfig,
    dbus_conn: Arc<dyn DbusConnectionPort>,
    /// What controls asked of the media players, shared with the MPRIS watcher.
    mpris_requests: MprisRequests,
    started: HashSet<SignalKind>,
    /// The disk readings and queries, kept across sampler restarts.
    disks: DiskMonitor,
    /// The running metrics sampler, aborted once no module subscribes to metrics.
    metrics_task: Option<tokio::task::JoinHandle<()>>,
    /// The running audio service, aborted once no module subscribes to audio. One that ended by
    /// itself stays here, so `ensure` does not restart it on every render.
    audio_task: Option<tokio::task::JoinHandle<()>>,
}

impl AdapterSupervisor {
    #[must_use]
    pub(crate) fn new(
        hub: Arc<SignalHub>,
        app_env: Arc<AppEnvironment>,
        dbus_conn: Arc<dyn DbusConnectionPort>,
    ) -> Self {
        let metrics_config = hub.config_rx().borrow().metrics().clone();
        Self {
            mpris_requests: MprisRequests::new(hub.mpris_tx()),
            hub,
            app_env,
            metrics_config,
            dbus_conn,
            started: HashSet::new(),
            disks: DiskMonitor::system(),
            metrics_task: None,
            audio_task: None,
        }
    }

    /// The environment the adapters find their sockets and directories through.
    pub(crate) const fn app_env(&self) -> &Arc<AppEnvironment> {
        &self.app_env
    }

    /// The shared session and system bus connection the D-Bus adapters and controls use.
    pub(crate) const fn dbus_conn(&self) -> &Arc<dyn DbusConnectionPort> {
        &self.dbus_conn
    }

    /// The requests a media control publishes to before it is sent.
    pub(crate) const fn mpris_requests(&self) -> &MprisRequests {
        &self.mpris_requests
    }

    /// Marks `kind` as already running at boot, so a later `ensure` for the
    /// same kind is a no-op instead of starting a second watcher.
    pub(crate) fn mark_started(&mut self, kind: SignalKind) {
        self.started.insert(kind);
    }

    /// Starts the adapter behind `kind` the first time it's asked for, and
    /// does nothing on every later call — including a failed first attempt,
    /// which is treated as terminal for the session rather than retried on
    /// every render (see `SPEC.md`'s Risks: a signal whose adapter refuses
    /// to start leaves its subscriber silently blank).
    ///
    /// A metrics sampler that has ended, and an adapter `release_unused` stopped, is started
    /// again.
    pub(crate) async fn ensure(&mut self, kind: SignalKind) {
        self.forget_ended_metrics();
        if !self.started.insert(kind) {
            return;
        }

        match kind {
            SignalKind::Mpris => self.start_mpris().await,
            SignalKind::Battery => self.start_battery().await,
            SignalKind::Brightness => self.start_brightness(),
            SignalKind::Audio => self.start_audio(),
            SignalKind::Metrics => self.start_metrics(),
            SignalKind::Hyprland => self.spawn_hyprland(),
            SignalKind::Time => self.spawn_time(),
            SignalKind::Systray
            | SignalKind::SystrayMenu
            | SignalKind::DBus
            | SignalKind::Bars
            | SignalKind::Notifications => {}
        }
    }

    /// Starts the MPRIS watcher on the shared bus, logging a watcher that cannot start.
    async fn start_mpris(&self) {
        let adapter =
            cranky_mpris::adapters::zbus::ZbusMprisAdapter::new(self.dbus_conn.clone(), &self.hub)
                .with_requests(self.mpris_requests.clone());
        if let Err(error) = adapter.start_watching().await {
            log_mpris_start_failed(&error);
        }
    }

    /// Starts the `UPower` watcher on the shared bus, logging a watcher that cannot start.
    async fn start_battery(&self) {
        let adapter = cranky_battery::adapters::zbus::ZbusBatteryAdapter::new(
            self.dbus_conn.clone(),
            &self.hub,
        );
        if let Err(error) = adapter.start_watching().await {
            log_battery_start_failed(&error);
        }
    }

    /// Starts the brightness service on the backlights and the DDC/CI monitors of this machine.
    /// A backlight is set through the login manager and, failing that, its device file; a
    /// monitor through DDC/CI.
    fn start_brightness(&self) {
        use cranky_brightness::adapters::{
            BrightnessService, CombinedSource, DdcBacklights, FallbackWriter, I2cTransport,
            LevelWatcher, Login1Writer, RoutingWriter, SysfsBacklights,
        };
        let Some(requests) = self.hub.take_brightness_requests() else {
            return;
        };
        let sysfs = Arc::new(SysfsBacklights::system());
        let panel_writer = FallbackWriter::new(Arc::new(Login1Writer::new()), sysfs.clone());
        let ddc = Arc::new(DdcBacklights::new(
            "/sys/class/drm",
            Arc::new(I2cTransport::new()),
        ));
        let source = CombinedSource::new(vec![sysfs.clone(), ddc.clone()]);
        let writer = RoutingWriter::new(ddc, Arc::new(panel_writer));
        let changed = Arc::new(tokio::sync::Notify::new());
        let watcher = LevelWatcher::start(&sysfs, changed.clone());
        let service = BrightnessService::new((Arc::new(source), Arc::new(writer)), &self.hub);
        tokio::spawn(async move {
            let _watching = watcher;
            service.run(requests, changed).await;
        });
    }

    /// Starts the audio service on the Pulse server the environment names.
    fn start_audio(&mut self) {
        use cranky_audio::adapters::{AudioService, PulseServer};
        let server = PulseServer::new(
            self.app_env.pulse(),
            self.app_env.xdg_runtime_dir().as_path(),
        );
        let service = AudioService::new(Box::new(server), &self.hub);
        self.audio_task = Some(tokio::spawn(service.run(self.hub.audio_requests())));
    }

    /// Stops the adapters whose signal no loaded module subscribes to any more, so a later
    /// `ensure` starts them again. Only the metrics sampler and the audio service are stopped
    /// this way.
    pub(crate) fn release_unused(&mut self, active: &HashSet<SignalKind>) {
        if !active.contains(&SignalKind::Metrics) {
            self.stop_metrics();
        }
        if !active.contains(&SignalKind::Audio) {
            self.stop_audio();
        }
    }

    fn stop_metrics(&mut self) {
        if let Some(task) = self.metrics_task.take() {
            task.abort();
            self.started.remove(&SignalKind::Metrics);
        }
    }

    /// Aborts the audio service, which closes its connection, and resets the state it published.
    fn stop_audio(&mut self) {
        if let Some(task) = self.audio_task.take() {
            task.abort();
            self.started.remove(&SignalKind::Audio);
            self.hub.audio_tx().send_replace(AudioState::default());
        }
    }

    /// Forgets a metrics sampler whose task has ended, so `ensure` starts a new one.
    fn forget_ended_metrics(&mut self) {
        if self
            .metrics_task
            .as_ref()
            .is_some_and(tokio::task::JoinHandle::is_finished)
        {
            self.metrics_task = None;
            self.started.remove(&SignalKind::Metrics);
        }
    }

    /// Starts the metrics sampler with the `[metrics]` settings the supervisor was built with,
    /// and keeps its task so it can be stopped.
    fn start_metrics(&mut self) {
        let adapter = SysinfoAdapter::new(
            self.metrics_config.clone(),
            self.hub.clone(),
            self.disks.clone(),
        );
        self.metrics_task = Some(adapter.start());
    }

    /// Spawns the Hyprland event loop that feeds the hub, in its own `hyprland_adapter` span.
    fn spawn_hyprland(&self) {
        let adapter = HyprlandAdapter::new(self.app_env.clone());
        let hub = self.hub.clone();
        tokio::spawn(
            async move {
                adapter.run(hub).await;
            }
            .instrument(tracing::info_span!("hyprland_adapter")),
        );
    }

    /// Spawns the time adapter that feeds the hub, in its own `time_adapter` span.
    fn spawn_time(&self) {
        let hub = self.hub.clone();
        tokio::spawn(super::time_adapter::run(hub).instrument(tracing::info_span!("time_adapter")));
    }
}

/// Logs that the MPRIS watcher could not start on demand.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_mpris_start_failed(error: &cranky_dbus::ports::DbusConnectionError) {
    tracing::error!("Failed to start MPRIS watcher on demand: {error}");
}

/// Logs that the `UPower` watcher could not start on demand.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_battery_start_failed(error: &cranky_dbus::ports::DbusConnectionError) {
    tracing::error!("Failed to start battery watcher on demand: {error}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_audio::test_support::FakePulse;
    use cranky_config::domain::Config;
    use cranky_dbus::ports::DisconnectedBus;
    use cranky_events::state::audio::{AudioChange, AudioRequest, AudioTarget};

    fn test_env() -> Arc<AppEnvironment> {
        Arc::new(AppEnvironment::new(
            cranky_env::domain::BaseDirectories::new(cranky_env::domain::XdgDirs::new(
                cranky_env::domain::XdgStateHome::new(std::path::PathBuf::from("/tmp")),
                cranky_env::domain::CrankyConfigDir::new(std::path::PathBuf::from(
                    "/tmp/.config/cranky",
                )),
                cranky_env::domain::XdgRuntimeDir::new(std::path::PathBuf::from("/tmp")),
            )),
            cranky_env::domain::RustLog::new(String::new()),
            None,
        ))
    }

    #[test]
    fn test_ensure_metrics_is_idempotent() {
        cranky_test_utils::block_on(async {
            let hub = Arc::new(SignalHub::new(Config::default()));
            let mut supervisor = AdapterSupervisor::new(hub, test_env(), Arc::new(DisconnectedBus));

            assert!(!supervisor.started.contains(&SignalKind::Metrics));
            supervisor.ensure(SignalKind::Metrics).await;
            assert!(supervisor.started.contains(&SignalKind::Metrics));
            // Second call must not start a second poller — nothing observable
            // to assert on directly, but it must not panic or double-insert.
            supervisor.ensure(SignalKind::Metrics).await;
            assert_eq!(supervisor.started.len(), 1);
        });
    }

    #[test]
    fn test_mark_started_prevents_later_ensure() {
        cranky_test_utils::block_on(async {
            let hub = Arc::new(SignalHub::new(Config::default()));
            let mut supervisor = AdapterSupervisor::new(hub, test_env(), Arc::new(DisconnectedBus));

            supervisor.mark_started(SignalKind::Time);
            // No task should be spawned for a kind marked started at boot.
            supervisor.ensure(SignalKind::Time).await;
            assert_eq!(supervisor.started.len(), 1);
        });
    }

    /// An on-demand metrics sampler is built with the `[metrics]` settings of the configuration
    /// the bar started with.
    #[test]
    fn test_supervisor_keeps_the_configured_metrics_settings() {
        let metrics: MetricsConfig = toml::from_str("update_interval_ms = 2500").unwrap();
        let hub = Arc::new(SignalHub::new(Config::default().with_metrics(metrics)));

        let supervisor = AdapterSupervisor::new(hub, test_env(), Arc::new(DisconnectedBus));

        assert_eq!(supervisor.metrics_config.update_interval_ms().value(), 2500);
    }

    /// A supervisor over a hub with the default configuration and a bus that refuses every call.
    fn disconnected_supervisor(hub: &Arc<SignalHub>) -> AdapterSupervisor {
        AdapterSupervisor::new(hub.clone(), test_env(), Arc::new(DisconnectedBus))
    }

    /// The tasks alive on the current runtime, to tell whether `ensure` spawned one.
    fn alive_tasks() -> usize {
        tokio::runtime::Handle::current()
            .metrics()
            .num_alive_tasks()
    }

    /// Metrics, Hyprland and Time each start as one spawned task. Nothing awaits after the
    /// Hyprland one, so it is dropped with the runtime before it ever polls the real socket.
    #[test]
    fn test_ensure_spawns_one_task_per_polled_adapter() {
        cranky_test_utils::block_on(async {
            let hub = Arc::new(SignalHub::new(Config::default()));
            let mut supervisor = disconnected_supervisor(&hub);
            let before = alive_tasks();

            supervisor.ensure(SignalKind::Metrics).await;
            assert_eq!(alive_tasks().checked_sub(before), Some(1), "metrics");
            supervisor.ensure(SignalKind::Time).await;
            assert_eq!(alive_tasks().checked_sub(before), Some(2), "time");
            supervisor.ensure(SignalKind::Hyprland).await;
            assert_eq!(alive_tasks().checked_sub(before), Some(3), "hyprland");
        });
    }

    /// A supervisor whose audio service finds no server, under a home of its own.
    fn audio_supervisor(
        home: &cranky_test_utils::TestHome,
        hub: &Arc<SignalHub>,
    ) -> AdapterSupervisor {
        AdapterSupervisor::new(hub.clone(), home.env(), Arc::new(DisconnectedBus))
    }

    #[test]
    fn test_ensure_audio_starts_one_service() {
        cranky_test_utils::block_on(async {
            let home = cranky_test_utils::TestHome::new("supervisor-audio");
            let hub = Arc::new(SignalHub::new(Config::default()));
            let mut supervisor = audio_supervisor(&home, &hub);
            let before = alive_tasks();
            supervisor.ensure(SignalKind::Audio).await;
            supervisor.ensure(SignalKind::Audio).await;
            assert_eq!(alive_tasks().checked_sub(before), Some(1));
        });
    }

    #[test]
    fn test_ensure_notifications_starts_nothing_and_leaves_its_requests() {
        cranky_test_utils::block_on(async {
            let hub = Arc::new(SignalHub::new(Config::default()));
            let mut supervisor = disconnected_supervisor(&hub);
            let before = alive_tasks();
            supervisor.ensure(SignalKind::Notifications).await;
            assert_eq!(alive_tasks(), before);
            let lender = hub.notification_requests();
            assert!(futures_util::FutureExt::now_or_never(lender.borrow()).is_some());
        });
    }

    /// Once no module subscribes to audio, the service is stopped and its state reset, and a
    /// later `ensure` starts a fresh one.
    #[test]
    fn test_release_unused_stops_audio_resets_its_state_and_ensure_restarts_it() {
        cranky_test_utils::block_on(async {
            let home = cranky_test_utils::TestHome::new("supervisor-release");
            let hub = Arc::new(SignalHub::new(Config::default()));
            let mut supervisor = audio_supervisor(&home, &hub);
            let before = alive_tasks();
            supervisor.ensure(SignalKind::Audio).await;
            hub.audio_tx()
                .send_replace(AudioState::connected(None, None));

            supervisor.release_unused(&HashSet::new());
            assert_eq!(*hub.audio_rx().borrow(), AudioState::default());
            tokio::task::yield_now().await;
            assert_eq!(alive_tasks(), before, "stopped");

            supervisor.ensure(SignalKind::Audio).await;
            assert_eq!(alive_tasks().checked_sub(before), Some(1), "restarted");
        });
    }

    /// Waits until the audio service of `hub` has published a server it read.
    async fn audio_available(hub: &SignalHub) {
        let mut state = hub.audio_rx();
        let read = state.wait_for(|state| *state != AudioState::default());
        tokio::time::timeout(std::time::Duration::from_secs(5), read)
            .await
            .expect("a read in time")
            .expect("the hub is alive");
    }

    fn set_sink_volume(hub: &SignalHub, percent: i64) {
        let change = AudioChange::SetVolume(percent);
        hub.request_audio(AudioRequest::new(AudioTarget::Sink, change));
    }

    /// Asks for one volume while the service is stopped and for another once it runs again, and
    /// returns how many changes the server was asked to make.
    async fn writes_around_a_restart(home: &cranky_test_utils::TestHome) -> usize {
        let fake = fake_pulse(home);
        let hub = Arc::new(SignalHub::new(Config::default()));
        let mut supervisor = audio_supervisor(home, &hub);
        supervisor.ensure(SignalKind::Audio).await;
        audio_available(&hub).await;
        supervisor.release_unused(&HashSet::new());
        set_sink_volume(&hub, 10);
        supervisor.ensure(SignalKind::Audio).await;
        audio_available(&hub).await;
        set_sink_volume(&hub, 30);
        let mut state = hub.audio_rx();
        let applied = state.wait_for(|state| state.sink().is_some_and(|sink| sink.volume() == 30));
        tokio::time::timeout(std::time::Duration::from_secs(5), applied)
            .await
            .expect("the volume in time")
            .expect("the hub is alive");
        fake.writes().len()
    }

    fn fake_pulse(home: &cranky_test_utils::TestHome) -> FakePulse {
        let directory = home.xdg_runtime_dir().as_path().join("pulse");
        std::fs::create_dir_all(&directory).unwrap();
        FakePulse::start(&directory.join("native")).unwrap()
    }

    #[test]
    fn test_only_requests_made_while_the_audio_service_runs_reach_the_server() {
        cranky_test_utils::block_on(async {
            let home = cranky_test_utils::TestHome::new("supervisor-requests");
            assert_eq!(writes_around_a_restart(&home).await, 1);
        });
    }

    /// Starts the sampler and the audio service, releases all but `active`, and returns which
    /// of the two are still counted as started.
    async fn started_after_releasing(active: SignalKind) -> [bool; 2] {
        let home = cranky_test_utils::TestHome::new("supervisor-one");
        let hub = Arc::new(SignalHub::new(Config::default()));
        let mut supervisor = audio_supervisor(&home, &hub);
        supervisor.ensure(SignalKind::Metrics).await;
        supervisor.ensure(SignalKind::Audio).await;
        supervisor.release_unused(&HashSet::from([active]));
        [SignalKind::Metrics, SignalKind::Audio].map(|kind| supervisor.has_started(kind))
    }

    #[test]
    fn test_release_unused_stops_only_the_unsubscribed_one() {
        cranky_test_utils::block_on(async {
            assert_eq!(
                started_after_releasing(SignalKind::Audio).await,
                [false, true]
            );
            assert_eq!(
                started_after_releasing(SignalKind::Metrics).await,
                [true, false]
            );
        });
    }

    /// Once no module subscribes to metrics, the sampler's task is stopped, and a later
    /// `ensure` starts a fresh one.
    #[test]
    fn test_release_unused_stops_the_sampler_and_ensure_restarts_it() {
        cranky_test_utils::block_on(async {
            let hub = Arc::new(SignalHub::new(Config::default()));
            let mut supervisor = disconnected_supervisor(&hub);
            let before = alive_tasks();
            supervisor.ensure(SignalKind::Metrics).await;
            supervisor.release_unused(&HashSet::from([SignalKind::Metrics]));
            assert_eq!(
                alive_tasks().checked_sub(before),
                Some(1),
                "still subscribed"
            );

            supervisor.release_unused(&HashSet::new());
            tokio::task::yield_now().await;
            assert_eq!(alive_tasks(), before, "stopped");
            assert!(!supervisor.started.contains(&SignalKind::Metrics));

            supervisor.ensure(SignalKind::Metrics).await;
            assert_eq!(alive_tasks().checked_sub(before), Some(1), "restarted");
        });
    }

    /// A sampler whose task ended on its own is started again by the next `ensure`.
    #[test]
    fn test_ensure_restarts_a_sampler_that_ended() {
        cranky_test_utils::block_on(async {
            let hub = Arc::new(SignalHub::new(Config::default()));
            let mut supervisor = disconnected_supervisor(&hub);
            supervisor.ensure(SignalKind::Metrics).await;
            let ended = supervisor.metrics_task.take().unwrap();
            ended.abort();
            let _ = ended.await;
            supervisor.metrics_task = Some(tokio::spawn(std::future::ready(())));
            tokio::task::yield_now().await;

            let before = alive_tasks();
            supervisor.ensure(SignalKind::Metrics).await;

            assert_eq!(alive_tasks().checked_sub(before), Some(1));
            assert!(!supervisor.metrics_task.as_ref().unwrap().is_finished());
        });
    }

    #[test]
    fn test_ensure_systray_and_dbus_start_nothing() {
        cranky_test_utils::block_on(async {
            let hub = Arc::new(SignalHub::new(Config::default()));
            let mut supervisor = disconnected_supervisor(&hub);
            let before = alive_tasks();

            supervisor.ensure(SignalKind::Systray).await;
            supervisor.ensure(SignalKind::DBus).await;

            assert_eq!(alive_tasks(), before);
            assert!(supervisor.started.contains(&SignalKind::Systray));
            assert!(supervisor.started.contains(&SignalKind::DBus));
        });
    }

    #[test]
    fn test_ensure_time_feeds_the_hub() {
        cranky_test_utils::block_on(async {
            let hub = Arc::new(SignalHub::new(Config::default()));
            let mut time_rx = hub.time_rx();
            let mut supervisor = disconnected_supervisor(&hub);

            supervisor.ensure(SignalKind::Time).await;

            tokio::time::timeout(std::time::Duration::from_secs(3), time_rx.changed())
                .await
                .expect("a tick within three seconds")
                .expect("the hub is alive");
        });
    }

    /// Asks a supervisor over a disconnected bus for MPRIS, and asserts the kind counts as started.
    async fn ensure_mpris_and_check_it_counts_as_started() {
        let hub = Arc::new(SignalHub::new(Config::default()));
        let mut supervisor = disconnected_supervisor(&hub);
        supervisor.ensure(SignalKind::Mpris).await;
        assert!(supervisor.started.contains(&SignalKind::Mpris));
    }

    /// Asks a supervisor over a disconnected bus for the battery, and asserts the kind counts as
    /// started.
    async fn ensure_battery_and_check_it_counts_as_started(hub: &Arc<SignalHub>) {
        let mut supervisor = disconnected_supervisor(hub);
        supervisor.ensure(SignalKind::Battery).await;
        assert!(supervisor.started.contains(&SignalKind::Battery));
    }

    /// A battery watcher that cannot start is logged, and the kind still counts as started, so
    /// it is not retried; the battery state stays absent.
    #[test]
    fn test_ensure_battery_logs_a_watcher_that_cannot_start() {
        let hub = Arc::new(SignalHub::new(Config::default()));
        let logs = cranky_test_utils::capture_logs(|| {
            cranky_test_utils::block_on(ensure_battery_and_check_it_counts_as_started(&hub));
        });
        let expected =
            "ERROR cranky::app::adapter_supervisor: Failed to start battery watcher on demand: ";
        assert!(logs.contains(expected), "{logs}");
        assert!(!hub.battery_rx().borrow().is_present());
    }

    /// The first ask for the brightness takes the requests channel for the service, so a second
    /// ask has nothing left to start.
    #[test]
    fn test_ensure_brightness_starts_the_service_once() {
        let hub = Arc::new(SignalHub::new(Config::default()));
        cranky_test_utils::block_on(async {
            let mut supervisor = disconnected_supervisor(&hub);
            supervisor.ensure(SignalKind::Brightness).await;
            assert!(supervisor.started.contains(&SignalKind::Brightness));
            assert!(hub.take_brightness_requests().is_none());
        });
    }

    /// An MPRIS watcher that cannot start is logged, and the kind still counts as started, so
    /// it is not retried.
    #[test]
    fn test_ensure_mpris_logs_a_watcher_that_cannot_start() {
        let logs = cranky_test_utils::capture_logs(|| {
            cranky_test_utils::block_on(ensure_mpris_and_check_it_counts_as_started());
        });
        assert!(
            logs.contains(
                "ERROR cranky::app::adapter_supervisor: Failed to start MPRIS watcher on demand: "
            ),
            "{logs}"
        );
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl AdapterSupervisor {
        /// Whether `kind` was started, or marked started, already.
        pub(crate) fn has_started(&self, kind: SignalKind) -> bool {
            self.started.contains(&kind)
        }
    }
}
