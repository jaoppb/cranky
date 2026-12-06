//! The `sysinfo`-backed sampler that gathers a `MetricsState` every update interval and
//! sends it on the hub's metrics channel.
mod readings;

use crate::features::metrics::domain::{
    CpuMetrics, CreateMetricsCommand, DeviceMetrics, DiskMetric, DiskName, DiskSpace, MemoryBytes,
    MemoryMetrics, MemoryUsage, MetricsConfig, MetricsState, MountPoint, NetworkMetrics, RawSensor,
    SystemMetrics, ThermalReadings,
};
use crate::shared::events::signals::SignalHub;
use readings::{
    cpu_metrics, disk_enabled, network_enabled, network_metrics, temperature_enabled,
    thermal_readings,
};
use std::sync::Arc;
use sysinfo::{Components, Disks, Networks, System};
use tokio::sync::watch;

pub(crate) struct SysinfoAdapter {
    config: MetricsConfig,
    hub: Arc<SignalHub>,
}

impl SysinfoAdapter {
    #[must_use]
    pub(crate) const fn new(config: MetricsConfig, hub: Arc<SignalHub>) -> Self {
        Self { config, hub }
    }

    /// Spawns the sampler and hands back its task, so the caller can stop it once no module
    /// subscribes to metrics any more.
    pub(crate) fn start(&self) -> tokio::task::JoinHandle<()> {
        let config = self.config.clone();
        let metrics_tx = self.hub.metrics_tx();

        tokio::spawn(sample_until_closed(config, metrics_tx))
    }
}

/// Sends a fresh sample on the metrics channel every update interval, until a send fails
/// because every receiver is gone. The task holds only the sender, never the hub, so the hub's
/// own receiver goes with the hub and the task ends once the hub and every subscriber are dropped.
async fn sample_until_closed(config: MetricsConfig, metrics_tx: watch::Sender<MetricsState>) {
    let mut sources = SysinfoSources::new();
    while metrics_tx.send(sources.gather(&config)).is_ok() {
        tokio::time::sleep(std::time::Duration::from_millis(
            config.update_interval_ms().value(),
        ))
        .await;
    }
}

/// The sysinfo readers a sampling pass refreshes: the host (`System`, for CPU and memory) and
/// the three device lists (disks, network interfaces and sensor components).
struct SysinfoSources {
    sys: System,
    networks: Networks,
    disks: Disks,
    components: Components,
}

impl SysinfoSources {
    /// Readers for this machine, with the device lists already enumerated.
    #[must_use]
    fn new() -> Self {
        Self {
            sys: System::new(),
            networks: Networks::new_with_refreshed_list(),
            disks: Disks::new_with_refreshed_list(),
            components: Components::new_with_refreshed_list(),
        }
    }

    /// Refreshes what `config` enables and reads it into one snapshot.
    #[must_use]
    fn gather(&mut self, config: &MetricsConfig) -> MetricsState {
        self.refresh(config);
        let cpu = self.cpu(config);
        let network = self.network(config);
        let disks = self.disk_metrics(config);
        let temperature = self.temperature(config);
        MetricsState::new(CreateMetricsCommand::new(
            SystemMetrics::new(cpu, self.memory()),
            DeviceMetrics::new(disks, network, temperature),
            config.clone(),
        ))
    }

    /// Refreshes the CPU and memory readings, then each device list `config` enables.
    fn refresh(&mut self, config: &MetricsConfig) {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        if network_enabled(config) {
            self.networks.refresh(true);
        }
        if disk_enabled(config) {
            self.disks.refresh(true);
        }
        if temperature_enabled(config) {
            self.components.refresh(true);
        }
    }

    /// The overall and per-core CPU usage, scaled as `config` asks.
    fn cpu(&self, config: &MetricsConfig) -> CpuMetrics {
        let per_core = self
            .sys
            .cpus()
            .iter()
            .map(sysinfo::Cpu::cpu_usage)
            .collect();
        cpu_metrics(self.sys.global_cpu_usage(), per_core, config.cpu())
    }

    /// The bytes every interface sent and received, or zero both ways when network is off.
    fn network(&self, config: &MetricsConfig) -> NetworkMetrics {
        let pairs = self
            .networks
            .values()
            .map(|data| (data.transmitted(), data.received()));
        network_metrics(config, pairs)
    }

    /// One reading per disk, or none when disk is off.
    fn disk_metrics(&self, config: &MetricsConfig) -> Vec<DiskMetric> {
        if !disk_enabled(config) {
            return Vec::new();
        }
        self.disks.iter().map(disk_metric).collect()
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

/// The name, mount point and space of `disk`, its used bytes being total minus available.
fn disk_metric(disk: &sysinfo::Disk) -> DiskMetric {
    DiskMetric::new(
        DiskName::new(disk.name().to_string_lossy()),
        MountPoint::new(disk.mount_point().to_string_lossy()),
        DiskSpace::new(
            MemoryBytes::new(disk.total_space()),
            MemoryBytes::new(disk.available_space()),
            MemoryBytes::new(disk.total_space().saturating_sub(disk.available_space())),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::metrics::domain::TemperatureMode;
    use crate::shared::config::domain::Config;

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

        let state = SysinfoSources::new().gather(&config);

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

        let state = SysinfoSources::new().gather(&config);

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
    fn space_of(disk: &crate::features::metrics::domain::DiskMetric) -> (u64, u64, u64) {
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
        let state = SysinfoSources::new().gather(&config);

        let readings = (state.network_tx.value(), state.network_rx.value());
        assert_eq!(readings, (0, 0));
        assert_eq!((state.disks.len(), state.temperature), (0, None));
        assert_eq!(state.config, config);
    }

    #[test]
    fn test_gather_reads_memory_and_swap_of_the_host() {
        let mut host = System::new();
        host.refresh_memory();
        let state = SysinfoSources::new().gather(&MetricsConfig::default());

        let totals = (state.memory_total.value(), state.swap_total.value());
        assert_eq!(totals, (host.total_memory(), host.total_swap()));
        assert!(state.memory_used.value() > 0);
        assert!(state.memory_used.value() <= state.memory_total.value());
        assert!(state.swap_used.value() <= state.swap_total.value());
    }

    #[test]
    fn test_gather_scales_one_reading_per_core_with_the_configured_mode() {
        let config = config_from(serde_json::json!({ "cpu": "disabled" }));
        let mut sources = SysinfoSources::new();
        let state = sources.gather(&config);
        let cores = sources.sys.cpus().len();

        let expected = vec![crate::features::metrics::domain::CpuUsage::new(0.0); cores];
        assert!(cores > 0);
        assert_eq!(state.per_core, expected);
        assert_eq!(state.cpu_usage.value().to_bits(), 0.0_f32.to_bits());
    }

    /// Says on stderr that a host test checked nothing real when the host has no `what`
    /// (`found` is 0); the pure steps in `readings` are what cover the logic on such a host.
    fn say_if_vacuous(found: usize, what: &str) {
        if found == 0 {
            eprintln!("VACUOUS: this host has no {what}, so this test checked only its absence");
        }
    }

    #[test]
    fn test_gather_reads_each_disk_when_disk_is_enabled() {
        let state =
            SysinfoSources::new().gather(&config_from(serde_json::json!({ "disk": "absolute" })));
        let fresh = Disks::new_with_refreshed_list();
        say_if_vacuous(fresh.list().len(), "disk");

        assert_eq!(state.disks.len(), fresh.list().len());
        for (metric, disk) in state.disks.iter().zip(fresh.list()) {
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
        assert_eq!((state.network_tx.value(), state.temperature), (0, None));
    }

    #[test]
    fn test_gather_reads_the_sensors_when_temperature_is_enabled() {
        let config = config_from(serde_json::json!({ "temperature": "celsius" }));
        let state = SysinfoSources::new().gather(&config);
        let fresh = Components::new_with_refreshed_list();
        let expected = ThermalReadings::from_sensors(
            fresh.iter().map(raw_sensor),
            None,
            &TemperatureMode::Celsius,
        );
        let (selected, sensors) = expected.into_parts();
        say_if_vacuous(sensors.len(), "plausible sensor reading");

        assert_eq!(state.temperature.is_some(), selected.is_some());
        assert_eq!(state.sensors.len(), sensors.len());
        assert_eq!(state.disks.len(), 0);
    }

    #[test]
    fn test_sysinfo_adapter_start() {
        crate::test_utils::block_on(async {
            let config: MetricsConfig = serde_json::from_value(serde_json::json!({
                "update_interval_ms": 10
            }))
            .unwrap();
            let hub = Arc::new(SignalHub::new(Config::default()));
            let mut rx = hub.metrics_rx().clone();

            let adapter = SysinfoAdapter::new(config, hub);
            adapter.start();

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
        crate::test_utils::block_on(async {
            let config: MetricsConfig = serde_json::from_value(serde_json::json!({
                "update_interval_ms": 10
            }))
            .unwrap();
            let hub = Arc::new(SignalHub::new(Config::default()));
            let mut rx = hub.metrics_rx();

            SysinfoAdapter::new(config, hub).start();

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
        crate::test_utils::block_on(async {
            let config = config_from(serde_json::json!({ "update_interval_ms": 10 }));
            let hub = Arc::new(SignalHub::new(Config::default()));
            let mut rx = hub.metrics_rx();
            let task = SysinfoAdapter::new(config, hub.clone()).start();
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
