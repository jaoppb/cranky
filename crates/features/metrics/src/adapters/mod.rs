//! The `sysinfo`-backed sampler that gathers a `MetricsState` every update interval and
//! sends it on the hub's metrics channel.
use cranky_config::domain::{CpuMode, DiskMode, MetricsConfig, NetworkMode, TemperatureMode};
use cranky_events::signals::SignalHub;
use cranky_events::state::metrics::{
    CpuMetrics, CpuSample, CreateMetricsCommand, DeviceMetrics, DiskMetric, InterfaceRate,
    InterfaceTraffic, Link, MemoryBytes, MemoryMetrics, MemoryUsage, MetricsState, NetworkMetrics,
    NetworkSpeed, RawSensor, SystemMetrics, ThermalReadings, interface_rates, network_rates,
};
use cranky_primitives::ModuleId;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sysinfo::{Components, Networks, System};
use tokio::sync::watch;

mod disks;
mod mounts;
mod processes;
mod statvfs;
pub use disks::DiskMonitor;
use disks::Settled;
use processes::{PRIMING_DELAY, ProcessReader, Watching, wait_for_next_pass};

/// Samples the machine with sysinfo on a timer and publishes each sample on the hub.
#[derive(Debug)]
pub struct SysinfoAdapter {
    config: MetricsConfig,
    hub: Arc<SignalHub>,
    disks: DiskMonitor,
}

impl SysinfoAdapter {
    /// A sampler that takes the readings `config` asks for, the disk ones from `disks`, and
    /// publishes them on `hub`.
    #[must_use]
    pub const fn new(config: MetricsConfig, hub: Arc<SignalHub>, disks: DiskMonitor) -> Self {
        Self { config, hub, disks }
    }

    /// Spawns the sampler and hands back its task, so the caller can stop it once no module
    /// subscribes to metrics any more.
    #[must_use]
    pub fn start(&self) -> tokio::task::JoinHandle<()> {
        let sampler = Sampler {
            config: self.config.clone(),
            disks: self.disks.clone(),
            metrics_tx: self.hub.metrics_tx(),
            watchers: self.hub.process_watchers_rx(),
        };

        tokio::spawn(sampler.sample_until_closed())
    }
}

/// The running sampler. It holds only the sender, never the hub, so the hub's own receiver goes
/// with the hub and the task ends once the hub and every subscriber are dropped.
struct Sampler {
    config: MetricsConfig,
    disks: DiskMonitor,
    metrics_tx: watch::Sender<MetricsState>,
    watchers: watch::Receiver<HashSet<ModuleId>>,
}

/// The first sample of a sampler, republished with its disks once their first queries settle.
struct EarlyPass {
    sample: MetricsState,
    settled: Settled,
}

impl Sampler {
    /// Sends a fresh sample on the metrics channel every update interval, until a send fails
    /// because every receiver is gone. The top processes are listed only while a module watches
    /// them; the pass after watching starts comes early, once sysinfo has had the time to
    /// measure each process's load.
    async fn sample_until_closed(mut self) {
        let mut sources = match SysinfoSources::new() {
            Ok(sources) => sources,
            Err(error) => return log_sources_unavailable(&error),
        };
        self.disks.restart();
        let mut first = self.query_disks();
        let mut before = Watching::Idle;
        while let Some((watching, sample)) = self.pass(&mut sources, before).await {
            let early = first.take().map(|settled| EarlyPass { sample, settled });
            self.pause(watching, early).await;
            before = watching;
            drop(self.query_disks());
        }
    }

    /// Takes and sends one sample, given whether anyone was watching the processes `before`.
    /// Returns it unless every receiver is gone.
    async fn pass(
        &mut self,
        sources: &mut SysinfoSources,
        before: Watching,
    ) -> Option<(Watching, MetricsState)> {
        let watching = Watching::from_watchers(&self.watchers.borrow_and_update());
        if watching.starts_after(before) {
            sources.prime_processes().await;
        }
        let sample = self.publish(sources, watching)?;
        Some((watching, sample))
    }

    /// Queries the disks when `config` enables them.
    fn query_disks(&self) -> Option<Settled> {
        disk_enabled(&self.config).then(|| self.disks.poll())
    }

    /// The latest disk readings, or none when disk is off.
    fn disk_readings(&self) -> Vec<DiskMetric> {
        if !disk_enabled(&self.config) {
            return Vec::new();
        }
        self.disks.readings()
    }

    /// Takes one sample and sends it, returning it unless every receiver is gone.
    fn publish(&self, sources: &mut SysinfoSources, watching: Watching) -> Option<MetricsState> {
        let disks = self.disk_readings();
        let sample = sources.gather(&self.config, Pass { watching, disks });
        self.metrics_tx.send(sample.clone()).ok()?;
        Some(sample)
    }

    /// Waits for the next pass, sending the `early` one when its disks settle before that.
    async fn pause(&mut self, watching: Watching, early: Option<EarlyPass>) {
        let interval = Duration::from_millis(self.config.update_interval_ms().value());
        let next = wait_for_next_pass(interval, watching, &mut self.watchers);
        tokio::pin!(next);
        if let Some(EarlyPass { sample, settled }) = early {
            tokio::select! {
                () = &mut next => return,
                () = settled.wait() => {}
            }
            // A closed channel ends the sampler at its next regular send.
            let _ = self
                .metrics_tx
                .send(sample.with_disks(self.disks.readings()));
        }
        next.await;
    }
}

/// Logs that sysinfo cannot read this machine, so no metrics are sampled; it is out of line to
/// keep its caller under `cognitive_complexity`.
fn log_sources_unavailable(error: &sysinfo::Error) {
    tracing::error!(target: "metrics", %error, "sysinfo cannot read this machine; metrics are off");
}

/// What one sampling pass is given besides the configuration.
struct Pass {
    watching: Watching,
    disks: Vec<DiskMetric>,
}

/// The sysinfo readers a sampling pass refreshes: the host (`System`, for CPU and memory) and
/// the two device lists (network interfaces and sensor components).
struct SysinfoSources {
    sys: System,
    networks: NetworkReader,
    components: Components,
    processes: ProcessReader,
}

impl SysinfoSources {
    /// Readers for this machine, with the device lists already enumerated, or why sysinfo
    /// cannot read it.
    fn new() -> Result<Self, sysinfo::Error> {
        Ok(Self {
            sys: System::new()?,
            networks: NetworkReader::new()?,
            components: Components::new_with_refreshed_list()?,
            processes: ProcessReader::new()?,
        })
    }

    /// Refreshes what `config` enables and reads it into one snapshot, with the disk readings
    /// of `pass`.
    #[must_use]
    fn gather(&mut self, config: &MetricsConfig, pass: Pass) -> MetricsState {
        let Pass { watching, disks } = pass;
        self.refresh(config, watching);
        let cpu = self.cpu(config);
        let network = self.network(config);
        let temperature = self.temperature(config);
        let state = MetricsState::new(CreateMetricsCommand::new(
            SystemMetrics::new(cpu, self.memory()),
            DeviceMetrics::new(disks, network, temperature),
            config.clone(),
        ));
        state
            .with_interfaces(self.interfaces(config))
            .with_processes(self.processes.lists(watching, config))
    }

    /// Lists the processes once, so the next listing can tell how busy each one was.
    async fn prime_processes(&mut self) {
        self.processes.refresh();
        tokio::time::sleep(PRIMING_DELAY).await;
    }

    /// Refreshes the CPU and memory readings, then each device list `config` enables.
    fn refresh(&mut self, config: &MetricsConfig, watching: Watching) {
        self.sys.refresh_cpu_usage();
        if watching == Watching::Watched {
            self.processes.refresh();
        }
        self.sys.refresh_memory();
        if network_enabled(config) {
            self.networks.refresh();
        }
        if temperature_enabled(config) {
            self.components.refresh(true);
        }
    }

    /// The overall and per-core CPU usage, scaled as `config` asks.
    fn cpu(&self, config: &MetricsConfig) -> CpuMetrics {
        let per_core = self.sys.cpus().iter().map(sysinfo::Cpu::usage).collect();
        cpu_metrics(self.sys.global_cpu_usage(), per_core, config.cpu())
    }

    /// The bytes per second the counted interfaces moved, or zero both ways when network is
    /// off.
    fn network(&self, config: &MetricsConfig) -> NetworkMetrics {
        network_metrics(config, self.networks.traffic(), self.networks.elapsed())
    }

    /// The rate of each counted interface, or none when network is off.
    fn interfaces(&self, config: &MetricsConfig) -> Vec<InterfaceRate> {
        if !network_enabled(config) {
            return Vec::new();
        }
        let elapsed = self.networks.elapsed();
        interface_rates(
            self.networks.traffic(),
            config.network_interfaces(),
            elapsed,
        )
    }

    /// The selected sensor's temperature and every plausible sensor, in the configured unit.
    fn temperature(&self, config: &MetricsConfig) -> ThermalReadings {
        let sensors = self.components.iter().map(raw_sensor);
        thermal_readings(config, sensors)
    }

    /// The used and total RAM and swap.
    fn memory(&self) -> MemoryMetrics {
        let sys = &self.sys;
        MemoryMetrics::new(
            MemoryUsage::new(
                MemoryBytes::new(sys.used_memory()),
                MemoryBytes::new(sys.total_memory()),
            ),
            MemoryUsage::new(
                MemoryBytes::new(sys.used_swap()),
                MemoryBytes::new(sys.total_swap()),
            ),
        )
    }
}

/// The label and Celsius reading of `component`.
fn raw_sensor(component: &sysinfo::Component) -> RawSensor {
    RawSensor::new(component.label(), component.temperature())
}

/// Where Linux lists the interfaces no hardware backs: loopback, bridges, veth pairs, tunnels.
const VIRTUAL_INTERFACES: &str = "/sys/devices/virtual/net";

/// sysinfo's interface counters and the time the latest refresh covers.
struct NetworkReader {
    networks: Networks,
    refreshed_at: Instant,
    elapsed: Duration,
}

impl NetworkReader {
    /// The interfaces of this machine, with the clock starting now.
    fn new() -> Result<Self, sysinfo::Error> {
        Ok(Self {
            networks: Networks::new_with_refreshed_list()?,
            refreshed_at: Instant::now(),
            elapsed: Duration::ZERO,
        })
    }

    /// Reads each interface's bytes since the previous refresh and the time that passed.
    fn refresh(&mut self) {
        self.networks.refresh(true);
        let now = Instant::now();
        self.elapsed = now.saturating_duration_since(self.refreshed_at);
        self.refreshed_at = now;
    }

    /// The time the latest refresh's byte counts cover.
    const fn elapsed(&self) -> Duration {
        self.elapsed
    }

    /// Each interface's name, link and bytes since the previous refresh.
    fn traffic(&self) -> impl Iterator<Item = InterfaceTraffic> + '_ {
        let root = Path::new(VIRTUAL_INTERFACES);
        self.networks.iter().map(move |(name, data)| {
            let bytes = (data.transmitted(), data.received());
            let name = name.to_string_lossy();
            InterfaceTraffic::new(name.as_ref(), link_in(root, name.as_ref()), bytes)
        })
    }
}

/// `Virtual` when `virtual_root` lists the interface `name`, otherwise `Physical`.
fn link_in(virtual_root: &Path, name: &str) -> Link {
    if virtual_root.join(name).exists() {
        Link::Virtual
    } else {
        Link::Physical
    }
}

/// Whether `config` sets a network mode other than `disabled`.
fn network_enabled(config: &MetricsConfig) -> bool {
    config
        .network()
        .is_some_and(|mode| *mode != NetworkMode::Disabled)
}

/// Whether `config` sets a disk mode other than `disabled`.
fn disk_enabled(config: &MetricsConfig) -> bool {
    config
        .disk()
        .is_some_and(|mode| *mode != DiskMode::Disabled)
}

/// Whether `config` sets a temperature mode other than `disabled`.
fn temperature_enabled(config: &MetricsConfig) -> bool {
    config
        .temperature()
        .is_some_and(|mode| *mode != TemperatureMode::Disabled)
}

/// The CPU usage `mode` asks for, from the overall usage and each core's usage as sysinfo
/// reports them. The core count `mode` may scale by is the number of per-core readings, or 1
/// when that number does not fit a `u16`.
fn cpu_metrics(global: f32, per_core: Vec<f32>, mode: &CpuMode) -> CpuMetrics {
    let nproc = f32::from(u16::try_from(per_core.len()).unwrap_or(1));
    CpuSample::new(global, nproc, per_core).normalize(mode)
}

/// The bytes per second the counted interfaces of `traffic` sent and received over `elapsed`,
/// counting the interfaces `config` lists, or the physical ones when it lists none. Zero both
/// ways, without reading `traffic`, when `config` leaves network off.
fn network_metrics(
    config: &MetricsConfig,
    traffic: impl IntoIterator<Item = InterfaceTraffic>,
    elapsed: Duration,
) -> NetworkMetrics {
    if !network_enabled(config) {
        return NetworkMetrics::new(NetworkSpeed::new(0), NetworkSpeed::new(0));
    }
    network_rates(traffic, config.network_interfaces(), elapsed)
}

/// The temperature readings of `sensors` for the sensor and scale `config` sets, with
/// nothing selected or listed when temperature is not configured or is `disabled`.
fn thermal_readings(
    config: &MetricsConfig,
    sensors: impl IntoIterator<Item = RawSensor>,
) -> ThermalReadings {
    config
        .temperature()
        .map_or_else(ThermalReadings::default, |mode| {
            ThermalReadings::from_sensors(sensors, config.temperature_sensor(), mode)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    impl From<Watching> for Pass {
        /// A pass with no disk reading.
        fn from(watching: Watching) -> Self {
            Self {
                watching,
                disks: Vec::new(),
            }
        }
    }
    use cranky_config::domain::Config;
    use cranky_config::domain::TemperatureMode;
    use sysinfo::Disks;

    #[test]
    fn test_sysinfo_adapter_gather_metrics_all_enabled() {
        let config: MetricsConfig = serde_json::from_value(serde_json::json!({
            "cpu": "percentage_0_100",
            "network": "tx_rx",
            "disk": "percentual",
            "temperature": "celsius",
            "update_interval_ms": 100
        }))
        .unwrap();

        let state = SysinfoSources::new()
            .expect("sysinfo reads this machine")
            .gather(&config, Watching::Idle.into());

        assert!(state.memory_total().value() > 0);
    }

    #[test]
    fn test_sysinfo_adapter_gather_metrics_all_disabled() {
        let config: MetricsConfig = serde_json::from_value(serde_json::json!({
            "cpu": "disabled",
            "network": "disabled",
            "disk": "disabled",
            "temperature": "disabled",
            "update_interval_ms": 100
        }))
        .unwrap();

        let state = SysinfoSources::new()
            .expect("sysinfo reads this machine")
            .gather(&config, Watching::Idle.into());

        assert_eq!(state.network_tx().value(), 0);
        assert_eq!(state.network_rx().value(), 0);
        assert_eq!(state.disks(), []);
        assert_eq!(state.temperature(), None);
    }

    /// A config read from `json`.
    fn config_from(json: serde_json::Value) -> MetricsConfig {
        serde_json::from_value(json).unwrap()
    }

    /// The `(total, available, used)` bytes of `disk`, as scripts see them.
    fn space_of(disk: &cranky_events::state::metrics::DiskMetric) -> (u64, u64, u64) {
        let json = serde_json::to_value(disk).unwrap();
        let bytes = |key: &str| json[key].as_u64().unwrap();
        (
            bytes("total_bytes"),
            bytes("available_bytes"),
            bytes("used_bytes"),
        )
    }

    #[test]
    fn test_gather_without_device_settings_reads_no_device() {
        let config = MetricsConfig::default();
        let state = SysinfoSources::new()
            .expect("sysinfo reads this machine")
            .gather(&config, Watching::Idle.into());

        let readings = (state.network_tx().value(), state.network_rx().value());
        assert_eq!(readings, (0, 0));
        assert_eq!((state.disks().len(), state.temperature()), (0, None));
        assert_eq!(state.config(), &config);
    }

    #[test]
    fn test_gather_reads_memory_and_swap_of_the_host() {
        let mut host = System::new().expect("sysinfo reads this machine");
        host.refresh_memory();
        let state = SysinfoSources::new()
            .expect("sysinfo reads this machine")
            .gather(&MetricsConfig::default(), Watching::Idle.into());

        let totals = (state.memory_total().value(), state.swap_total().value());
        assert_eq!(totals, (host.total_memory(), host.total_swap()));
        assert!(state.memory_used().value() > 0);
        assert!(state.memory_used().value() <= state.memory_total().value());
        assert!(state.swap_used().value() <= state.swap_total().value());
    }

    #[test]
    fn test_gather_scales_one_reading_per_core_with_the_configured_mode() {
        let config = config_from(serde_json::json!({ "cpu": "disabled" }));
        let mut sources = SysinfoSources::new().expect("sysinfo reads this machine");
        let state = sources.gather(&config, Watching::Idle.into());
        let cores = sources.sys.cpus().len();

        let expected = vec![cranky_events::state::metrics::CpuUsage::new(0.0); cores];
        assert!(cores > 0);
        assert_eq!(state.per_core(), expected);
        assert_eq!(state.cpu_usage().value().to_bits(), 0.0_f32.to_bits());
    }

    /// Says on stderr that a host test checked nothing real when the host has no `what`
    /// (`found` is 0); the pure steps in `readings` are what cover the logic on such a host.
    fn say_if_vacuous(found: usize, what: &str) {
        if found == 0 {
            eprintln!("VACUOUS: this host has no {what}, so this test checked only its absence");
        }
    }

    /// The disk readings of this machine once every mount has answered.
    fn host_disks() -> Vec<DiskMetric> {
        cranky_test_utils::block_on(async {
            let disks = DiskMonitor::system().with_timeout(Duration::from_secs(60));
            disks.poll().wait().await;
            disks.readings()
        })
    }

    #[test]
    fn test_gather_reads_each_disk_when_disk_is_enabled() {
        let readings = host_disks();
        let fresh = Disks::new_with_refreshed_list().expect("sysinfo lists the disks");
        say_if_vacuous(fresh.iter().count(), "disk");

        assert_eq!(readings.len(), fresh.iter().count());
        for (metric, disk) in readings.iter().zip(fresh.iter()) {
            let (total, available, used) = space_of(metric);
            assert_eq!(metric.name().as_str(), disk.name().to_string_lossy());
            assert_eq!(
                metric.mount_point().as_str(),
                disk.mount_point().to_string_lossy()
            );
            assert_eq!(
                (total, used),
                (disk.total_space(), total.saturating_sub(available))
            );
            let fresh_used = disk.total_space().saturating_sub(disk.available_space());
            assert!(available.abs_diff(disk.available_space()) <= available.abs_diff(fresh_used));
        }
    }

    #[test]
    fn test_gather_reads_the_sensors_when_temperature_is_enabled() {
        let config = config_from(serde_json::json!({ "temperature": "celsius" }));
        let state = SysinfoSources::new()
            .expect("sysinfo reads this machine")
            .gather(&config, Watching::Idle.into());
        let fresh = Components::new_with_refreshed_list().expect("sysinfo lists the sensors");
        let expected = ThermalReadings::from_sensors(
            fresh.iter().map(raw_sensor),
            None,
            &TemperatureMode::Celsius,
        );
        let (selected, sensors) = expected.into_parts();
        say_if_vacuous(sensors.len(), "plausible sensor reading");

        assert_eq!(state.temperature().is_some(), selected.is_some());
        assert_eq!(state.sensors().len(), sensors.len());
        assert_eq!(state.disks().len(), 0);
    }

    #[test]
    fn test_sysinfo_adapter_start() {
        cranky_test_utils::block_on(async {
            let config: MetricsConfig = serde_json::from_value(serde_json::json!({
                "update_interval_ms": 10
            }))
            .unwrap();
            let hub = Arc::new(SignalHub::new(Config::default()));
            let mut rx = hub.metrics_rx().clone();

            let adapter = SysinfoAdapter::new(config, hub, DiskMonitor::system());
            drop(adapter.start());

            // Wait for first update
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            let state = rx.borrow_and_update().clone();
            assert!(state.memory_total().value() > 0);
        });
    }

    /// After a sample is sent, the sampler waits the interval and sends another, for as long
    /// as the channel is open.
    #[test]
    fn test_sysinfo_adapter_keeps_sampling_every_interval() {
        cranky_test_utils::block_on(async {
            let config: MetricsConfig = serde_json::from_value(serde_json::json!({
                "update_interval_ms": 10
            }))
            .unwrap();
            let hub = Arc::new(SignalHub::new(Config::default()));
            let mut rx = hub.metrics_rx();

            drop(SysinfoAdapter::new(config, hub, DiskMonitor::system()).start());

            let samples = [
                next_sample(&mut rx).await,
                next_sample(&mut rx).await,
                next_sample(&mut rx).await,
            ];
            assert!(samples.iter().all(Option::is_some));
            assert!(
                samples
                    .iter()
                    .flatten()
                    .all(|state| state.memory_total().value() > 0)
            );
        });
    }

    /// Once the hub and every receiver are gone, the sampler's next send fails and its task
    /// ends on its own.
    #[test]
    fn test_sampler_ends_once_the_hub_and_every_receiver_are_dropped() {
        cranky_test_utils::block_on(async {
            let config = config_from(serde_json::json!({ "update_interval_ms": 10 }));
            let hub = Arc::new(SignalHub::new(Config::default()));
            let mut rx = hub.metrics_rx();
            let task = SysinfoAdapter::new(config, hub.clone(), DiskMonitor::system()).start();
            assert!(next_sample(&mut rx).await.is_some());

            drop((hub, rx));

            let wait = std::time::Duration::from_secs(5);
            let ended = tokio::time::timeout(wait, task).await;
            assert!(matches!(ended, Ok(Ok(()))), "{ended:?}");
        });
    }

    /// The next sample sent on `rx`, or `None` when none arrives within five seconds.
    async fn next_sample(
        rx: &mut tokio::sync::watch::Receiver<MetricsState>,
    ) -> Option<MetricsState> {
        let wait = std::time::Duration::from_secs(5);
        tokio::time::timeout(wait, rx.changed()).await.ok()?.ok()?;
        Some(rx.borrow_and_update().clone())
    }
}

#[cfg(test)]
mod tests_network {
    use super::*;

    #[test]
    fn test_an_interface_is_virtual_only_when_the_virtual_root_lists_it() {
        let root = std::env::temp_dir().join(format!("cranky-links-{}", std::process::id()));
        std::fs::create_dir_all(root.join("docker0")).unwrap();
        assert_eq!(link_in(&root, "docker0"), Link::Virtual);
        assert_eq!(link_in(&root, "wlan0"), Link::Physical);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn test_loopback_is_virtual_on_this_host() {
        let root = Path::new(VIRTUAL_INTERFACES);
        if root.exists() {
            assert_eq!(link_in(root, "lo"), Link::Virtual);
        }
    }

    #[test]
    fn test_refresh_measures_the_time_since_the_previous_refresh() {
        let mut reader = NetworkReader::new().expect("sysinfo lists the interfaces");
        std::thread::sleep(Duration::from_millis(20));
        reader.refresh();
        assert!(reader.elapsed() >= Duration::from_millis(20));
        let start = Instant::now();
        reader.refresh();
        reader.refresh();
        assert!(reader.elapsed() <= start.elapsed());
    }
}

#[cfg(test)]
mod tests_readings {
    use super::*;
    use cranky_events::state::metrics::{CpuUsage, Link, Temperature};

    /// A config with only `key` set to `mode`, every other setting at its default.
    fn config_with(key: &str, mode: &str) -> MetricsConfig {
        serde_json::from_value(serde_json::json!({ key: mode })).unwrap()
    }

    /// `predicate` on a config without `key`, with `key` disabled, and with `key` `enabled`.
    fn gate(predicate: fn(&MetricsConfig) -> bool, key: &str, enabled: &str) -> [bool; 3] {
        [
            predicate(&MetricsConfig::default()),
            predicate(&config_with(key, "disabled")),
            predicate(&config_with(key, enabled)),
        ]
    }

    #[test]
    fn test_each_device_is_enabled_only_by_a_mode_other_than_disabled() {
        let expected = [false, false, true];
        assert_eq!(gate(network_enabled, "network", "tx_rx"), expected);
        assert_eq!(gate(disk_enabled, "disk", "absolute"), expected);
        assert_eq!(gate(disk_enabled, "disk", "percentual"), expected);
        assert_eq!(
            gate(temperature_enabled, "temperature", "celsius"),
            expected
        );
        assert_eq!(
            gate(temperature_enabled, "temperature", "fahrenheit"),
            expected
        );
    }

    /// The overall and per-core usages of `cpu_metrics` over three cores in `mode`.
    fn three_cores(mode: &CpuMode) -> (CpuUsage, Vec<CpuUsage>) {
        cpu_metrics(30.0, vec![10.0, 20.0, 60.0], mode).into_parts()
    }

    #[test]
    fn test_cpu_metrics_scales_by_the_core_count_in_each_mode() {
        let cores = |values: [f32; 3]| values.map(CpuUsage::new).to_vec();
        let as_reported = (CpuUsage::new(30.0), cores([10.0, 20.0, 60.0]));
        assert_eq!(three_cores(&CpuMode::Percentage0to100), as_reported);
        let scaled = (CpuUsage::new(90.0), cores([10.0, 20.0, 60.0]));
        assert_eq!(three_cores(&CpuMode::PercentageNproc), scaled);
        let zeroed = (CpuUsage::new(0.0), cores([0.0; 3]));
        assert_eq!(three_cores(&CpuMode::Disabled), zeroed);
    }

    /// The `(tx, rx)` rates of `network_metrics` over one second under `config`, for a
    /// physical `eth0` and a virtual `lo`.
    fn rates(config: &MetricsConfig) -> (u64, u64) {
        let traffic = [
            InterfaceTraffic::new("eth0", Link::Physical, (100, 7)),
            InterfaceTraffic::new("lo", Link::Virtual, (20, 3000)),
        ];
        let metrics = network_metrics(config, traffic, Duration::from_secs(1));
        (metrics.tx().value(), metrics.rx().value())
    }

    #[test]
    fn test_network_metrics_counts_the_configured_interfaces_when_enabled() {
        assert_eq!(rates(&config_with("network", "tx_rx")), (100, 7));
        let listed: MetricsConfig = serde_json::from_value(serde_json::json!({
            "network": "tx_rx",
            "network_interfaces": ["lo"],
        }))
        .unwrap();
        assert_eq!(rates(&listed), (20, 3000));
    }

    #[test]
    fn test_network_metrics_is_zero_when_network_is_off() {
        assert_eq!(rates(&MetricsConfig::default()), (0, 0));
        assert_eq!(rates(&config_with("network", "disabled")), (0, 0));
    }

    /// The selected temperature of `sensors` under `config`.
    fn degrees(config: &MetricsConfig, sensors: &[(&str, f32)]) -> Option<Temperature> {
        let raw = sensors
            .iter()
            .map(|&(label, celsius)| RawSensor::new(label, Some(celsius)));
        thermal_readings(config, raw).into_parts().0
    }

    #[test]
    fn test_temperature_reads_the_configured_sensor_in_the_configured_scale() {
        let sensors = [("nvme Composite", 30.0), ("k10temp Tctl", 50.0)];
        let celsius = config_with("temperature", "celsius");
        assert_eq!(degrees(&celsius, &sensors), Some(Temperature::new(50.0)));
        let fahrenheit = config_with("temperature", "fahrenheit");
        assert_eq!(
            degrees(&fahrenheit, &sensors),
            Some(Temperature::new(122.0))
        );
        let picked: MetricsConfig = serde_json::from_value(serde_json::json!({
            "temperature": "celsius",
            "temperature_sensor": "NVME composite",
        }))
        .unwrap();
        assert_eq!(degrees(&picked, &sensors), Some(Temperature::new(30.0)));
    }

    #[test]
    fn test_temperature_is_absent_when_temperature_is_off() {
        let sensors = [("k10temp Tctl", 50.0)];
        assert_eq!(degrees(&MetricsConfig::default(), &sensors), None);
        let disabled = config_with("temperature", "disabled");
        assert_eq!(degrees(&disabled, &sensors), None);
        let raw = [RawSensor::new("k10temp Tctl", Some(50.0))];
        assert_eq!(thermal_readings(&disabled, raw), ThermalReadings::default());
    }

    #[test]
    fn test_a_pass_lists_processes_only_while_watched() {
        let config = MetricsConfig::default();
        let mut sources = SysinfoSources::new().expect("sysinfo reads this machine");
        let idle = sources.gather(&config, Watching::Idle.into());
        assert_eq!(idle.processes().by_cpu(), []);
        let watched = sources.gather(&config, Watching::Watched.into());
        assert_ne!(watched.processes().by_memory(), []);
        assert!(watched.processes().by_cpu().len() <= config.process_limit().value());
    }

    #[test]
    fn test_a_pass_lists_the_counted_interfaces_only_when_network_is_on() {
        let off = SysinfoSources::new()
            .expect("sysinfo reads this machine")
            .gather(&MetricsConfig::default(), Watching::Idle.into());
        assert_eq!(off.interfaces(), []);
        let listed: MetricsConfig = serde_json::from_value(serde_json::json!({
            "network": "tx_rx",
            "network_interfaces": ["no-such-interface"],
        }))
        .unwrap();
        let listed_on = SysinfoSources::new()
            .expect("sysinfo reads this machine")
            .gather(&listed, Watching::Idle.into());
        assert_eq!(listed_on.interfaces(), []);
    }
}
