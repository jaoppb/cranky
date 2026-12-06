//! The pure steps of a sampling pass: which device lists a config enables, and how the plain
//! values sysinfo reports become the CPU, network and temperature readings. They are kept
//! apart from the reading itself so each one can be checked with injected values.
use crate::features::metrics::domain::{
    CpuMetrics, CpuMode, CpuSample, DiskMode, InterfaceTraffic, MetricsConfig, NetworkMetrics,
    NetworkMode, NetworkSpeed, RawSensor, TemperatureMode, ThermalReadings, network_rates,
};
use std::time::Duration;

/// Whether `config` sets a network mode other than `disabled`.
pub(super) fn network_enabled(config: &MetricsConfig) -> bool {
    config
        .network()
        .is_some_and(|mode| *mode != NetworkMode::Disabled)
}

/// Whether `config` sets a disk mode other than `disabled`.
pub(super) fn disk_enabled(config: &MetricsConfig) -> bool {
    config
        .disk()
        .is_some_and(|mode| *mode != DiskMode::Disabled)
}

/// Whether `config` sets a temperature mode other than `disabled`.
pub(super) fn temperature_enabled(config: &MetricsConfig) -> bool {
    config
        .temperature()
        .is_some_and(|mode| *mode != TemperatureMode::Disabled)
}

/// The CPU usage `mode` asks for, from the overall usage and each core's usage as sysinfo
/// reports them. The core count `mode` may scale by is the number of per-core readings, or 1
/// when that number does not fit a `u16`.
pub(super) fn cpu_metrics(global: f32, per_core: Vec<f32>, mode: &CpuMode) -> CpuMetrics {
    let nproc = f32::from(u16::try_from(per_core.len()).unwrap_or(1));
    CpuSample::new(global, nproc, per_core).normalize(mode)
}

/// The bytes per second the counted interfaces of `traffic` sent and received over `elapsed`,
/// counting the interfaces `config` lists, or the physical ones when it lists none. Zero both
/// ways, without reading `traffic`, when `config` leaves network off.
pub(super) fn network_metrics(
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
pub(super) fn thermal_readings(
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
    use crate::features::metrics::domain::{CpuUsage, Link, Temperature};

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
}
