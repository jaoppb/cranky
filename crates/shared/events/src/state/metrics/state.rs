//! The metrics snapshot published to modules, with CPU usage scaled per the configured mode.
use super::command::{CpuMetrics, CreateMetricsCommand};
use super::interfaces::InterfaceRate;
use super::processes::ProcessLists;
use super::readings::SensorReading;
use super::readings::{CpuUsage, DiskMetric, MemoryBytes, NetworkSpeed, Temperature};
use cranky_config::domain::{CpuMode, MetricsConfig};
use serde::{Deserialize, Serialize};

/// The metrics snapshot the hub publishes to modules subscribed to `metrics`.
#[derive(Default, Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MetricsState {
    cpu_usage: CpuUsage,
    per_core: Vec<CpuUsage>,
    memory_used: MemoryBytes,
    memory_total: MemoryBytes,
    swap_used: MemoryBytes,
    swap_total: MemoryBytes,
    disks: Vec<DiskMetric>,
    network_tx: NetworkSpeed,
    network_rx: NetworkSpeed,
    /// The selected sensor's temperature, absent when that sensor gave no plausible reading
    /// or temperature is off; scripts then see no `temperature` key rather than a fake 0 °C.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    temperature: Option<Temperature>,
    /// Every sensor with a plausible reading, in the configured scale; empty while
    /// temperature is off.
    #[serde(default)]
    sensors: Vec<SensorReading>,
    /// The rate of each counted interface; empty while network is off.
    #[serde(default)]
    interfaces: Vec<InterfaceRate>,
    /// The top processes; empty unless a module is watching them.
    #[serde(default)]
    processes: ProcessLists,
    config: MetricsConfig,
}

/// One raw CPU reading as sysinfo reports it, before the configured mode scales it: the
/// overall usage, the number of cores, and each core's usage.
#[derive(Debug, Clone, PartialEq)]
pub struct CpuSample {
    global: f32,
    nproc: f32,
    per_core: Vec<f32>,
}

impl CpuSample {
    /// Pairs the machine-wide CPU load, the load in cores and the load of each core.
    #[must_use]
    pub const fn new(global: f32, nproc: f32, per_core: Vec<f32>) -> Self {
        Self {
            global,
            nproc,
            per_core,
        }
    }

    /// Scales this reading as `mode` asks: as reported, multiplied by the core count, or
    /// zeroed when CPU usage is off.
    #[must_use]
    pub fn normalize(self, mode: &CpuMode) -> CpuMetrics {
        let Self {
            global,
            nproc,
            per_core,
        } = self;
        match mode {
            CpuMode::Percentage0to100 => CpuMetrics::new(
                CpuUsage::new(global),
                per_core.into_iter().map(CpuUsage::new).collect(),
            ),
            CpuMode::PercentageNproc => CpuMetrics::new(
                CpuUsage::new(global * nproc),
                per_core.into_iter().map(CpuUsage::new).collect(),
            ),
            CpuMode::Disabled => CpuMetrics::new(
                CpuUsage::new(0.0),
                per_core.into_iter().map(|_| CpuUsage::new(0.0)).collect(),
            ),
        }
    }
}

impl MetricsState {
    /// Builds the snapshot a sampler pass produced.
    #[must_use]
    pub fn new(cmd: CreateMetricsCommand) -> Self {
        let (system, devices, config) = cmd.into_parts();
        let (cpu, memory) = system.into_parts();
        let (disks, network, thermal) = devices.into_parts();
        let (temperature, sensors) = thermal.into_parts();
        let (cpu_usage, per_core) = cpu.into_parts();
        Self {
            cpu_usage,
            per_core,
            memory_used: memory.used(),
            memory_total: memory.total(),
            swap_used: memory.swap_used(),
            swap_total: memory.swap_total(),
            disks,
            network_tx: network.tx(),
            network_rx: network.rx(),
            temperature,
            sensors,
            interfaces: Vec::new(),
            processes: ProcessLists::default(),
            config,
        }
    }

    /// This snapshot with the rate of each counted interface replaced.
    #[must_use]
    pub fn with_interfaces(mut self, interfaces: Vec<InterfaceRate>) -> Self {
        self.interfaces = interfaces;
        self
    }

    /// This snapshot with the top processes replaced.
    #[must_use]
    pub fn with_processes(mut self, processes: ProcessLists) -> Self {
        self.processes = processes;
        self
    }

    /// The rate of each counted interface.
    #[must_use]
    pub fn interfaces(&self) -> &[InterfaceRate] {
        &self.interfaces
    }

    /// The top processes, empty unless a module is watching them.
    #[must_use]
    pub const fn processes(&self) -> &ProcessLists {
        &self.processes
    }

    /// This snapshot with the overall CPU load replaced.
    #[must_use]
    pub const fn with_cpu_usage(mut self, cpu_usage: CpuUsage) -> Self {
        self.cpu_usage = cpu_usage;
        self
    }

    /// This snapshot with the load of each core replaced.
    #[must_use]
    pub fn with_per_core(mut self, per_core: Vec<CpuUsage>) -> Self {
        self.per_core = per_core;
        self
    }

    /// This snapshot with the memory in use replaced.
    #[must_use]
    pub const fn with_memory_used(mut self, memory_used: MemoryBytes) -> Self {
        self.memory_used = memory_used;
        self
    }

    /// This snapshot with the total memory replaced.
    #[must_use]
    pub const fn with_memory_total(mut self, memory_total: MemoryBytes) -> Self {
        self.memory_total = memory_total;
        self
    }

    /// This snapshot with the swap in use replaced.
    #[must_use]
    pub const fn with_swap_used(mut self, swap_used: MemoryBytes) -> Self {
        self.swap_used = swap_used;
        self
    }

    /// This snapshot with the total swap replaced.
    #[must_use]
    pub const fn with_swap_total(mut self, swap_total: MemoryBytes) -> Self {
        self.swap_total = swap_total;
        self
    }

    /// This snapshot with the disks that were read replaced.
    #[must_use]
    pub fn with_disks(mut self, disks: Vec<DiskMetric>) -> Self {
        self.disks = disks;
        self
    }

    /// This snapshot with the speed data is sent at replaced.
    #[must_use]
    pub const fn with_network_tx(mut self, network_tx: NetworkSpeed) -> Self {
        self.network_tx = network_tx;
        self
    }

    /// This snapshot with the speed data is received at replaced.
    #[must_use]
    pub const fn with_network_rx(mut self, network_rx: NetworkSpeed) -> Self {
        self.network_rx = network_rx;
        self
    }

    /// This snapshot with the selected sensor's temperature replaced.
    #[must_use]
    pub const fn with_temperature(mut self, temperature: Option<Temperature>) -> Self {
        self.temperature = temperature;
        self
    }

    /// This snapshot with the sensors with a plausible reading replaced.
    #[must_use]
    pub fn with_sensors(mut self, sensors: Vec<SensorReading>) -> Self {
        self.sensors = sensors;
        self
    }

    /// This snapshot with the configuration the snapshot was taken under replaced.
    #[must_use]
    pub fn with_config(mut self, config: MetricsConfig) -> Self {
        self.config = config;
        self
    }

    /// The overall CPU load, in the configured mode.
    #[must_use]
    pub const fn cpu_usage(&self) -> &CpuUsage {
        &self.cpu_usage
    }

    /// The load of each core, in the configured mode.
    #[must_use]
    pub fn per_core(&self) -> &[CpuUsage] {
        &self.per_core
    }

    /// The memory in use.
    #[must_use]
    pub const fn memory_used(&self) -> &MemoryBytes {
        &self.memory_used
    }

    /// The swap in use.
    #[must_use]
    pub const fn swap_used(&self) -> &MemoryBytes {
        &self.swap_used
    }

    /// The total swap.
    #[must_use]
    pub const fn swap_total(&self) -> &MemoryBytes {
        &self.swap_total
    }

    /// Every sensor with a plausible reading, in the configured scale.
    #[must_use]
    pub fn sensors(&self) -> &[SensorReading] {
        &self.sensors
    }

    /// The configuration the snapshot was taken under.
    #[must_use]
    pub const fn config(&self) -> &MetricsConfig {
        &self.config
    }

    /// The total memory.
    #[must_use]
    pub const fn memory_total(&self) -> &MemoryBytes {
        &self.memory_total
    }

    /// Every disk that was read.
    #[must_use]
    pub fn disks(&self) -> &[DiskMetric] {
        &self.disks
    }

    /// The speed data is sent at.
    #[must_use]
    pub const fn network_tx(&self) -> &NetworkSpeed {
        &self.network_tx
    }

    /// The speed data is received at.
    #[must_use]
    pub const fn network_rx(&self) -> &NetworkSpeed {
        &self.network_rx
    }

    /// The selected sensor's temperature, or `None` when it gave no plausible reading.
    #[must_use]
    pub const fn temperature(&self) -> Option<&Temperature> {
        self.temperature.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::metrics::{
        DeviceMetrics, DiskName, DiskSpace, MemoryMetrics, MemoryUsage, MountPoint, NetworkMetrics,
        RawSensor, SystemMetrics, ThermalReadings,
    };
    use cranky_config::domain::TemperatureMode;

    /// A disk `sda` mounted on `/home`: 500 bytes, 120 available, 380 used.
    fn home_disk() -> DiskMetric {
        let space = DiskSpace::new(
            MemoryBytes::new(500),
            MemoryBytes::new(120),
            MemoryBytes::new(380),
        );
        DiskMetric::new(DiskName::new("sda"), MountPoint::new("/home"), space)
    }

    /// A command whose every reading holds a distinct value, carrying `disk` and `config`.
    fn command_with(disk: DiskMetric, config: MetricsConfig) -> CreateMetricsCommand {
        let cpu = CpuMetrics::new(
            CpuUsage::new(12.5),
            vec![CpuUsage::new(3.0), CpuUsage::new(7.0)],
        );
        let memory = MemoryMetrics::new(
            MemoryUsage::new(MemoryBytes::new(100), MemoryBytes::new(400)),
            MemoryUsage::new(MemoryBytes::new(30), MemoryBytes::new(90)),
        );
        let network = NetworkMetrics::new(NetworkSpeed::new(11), NetworkSpeed::new(22));
        let sensors = [RawSensor::new("k10temp Tctl", Some(5.0))];
        let thermal = ThermalReadings::from_sensors(sensors, None, &TemperatureMode::Fahrenheit);
        CreateMetricsCommand::new(
            SystemMetrics::new(cpu, memory),
            DeviceMetrics::new(vec![disk], network, thermal),
            config,
        )
    }

    #[test]
    fn test_new_moves_every_reading_into_its_own_field() {
        let config: MetricsConfig =
            serde_json::from_value(serde_json::json!({ "temperature": "fahrenheit" })).unwrap();
        let state = MetricsState::new(command_with(home_disk(), config.clone()));

        let expected = MetricsState {
            cpu_usage: CpuUsage::new(12.5),
            per_core: vec![CpuUsage::new(3.0), CpuUsage::new(7.0)],
            memory_used: MemoryBytes::new(100),
            memory_total: MemoryBytes::new(400),
            swap_used: MemoryBytes::new(30),
            swap_total: MemoryBytes::new(90),
            disks: vec![home_disk()],
            network_tx: NetworkSpeed::new(11),
            network_rx: NetworkSpeed::new(22),
            temperature: Some(Temperature::new(41.0)),
            sensors: vec![SensorReading::new("k10temp Tctl", Temperature::new(41.0))],
            interfaces: Vec::new(),
            processes: ProcessLists::default(),
            config,
        };
        assert_eq!(state, expected);
        let temperature = state.config.temperature();
        assert_eq!(temperature, Some(&TemperatureMode::Fahrenheit));
    }
}
