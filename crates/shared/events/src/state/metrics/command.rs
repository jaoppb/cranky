//! The raw readings of one sampling pass, grouped before they become a `MetricsState`.
use super::readings::ThermalReadings;
use super::readings::{CpuUsage, DiskMetric, MemoryBytes, NetworkSpeed};
use cranky_config::domain::MetricsConfig;

/// How much of one kind of memory is in use: used bytes out of the total.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryUsage {
    used: MemoryBytes,
    total: MemoryBytes,
}

impl MemoryUsage {
    /// Pairs the bytes used with the total.
    #[must_use]
    pub const fn new(used: MemoryBytes, total: MemoryBytes) -> Self {
        Self { used, total }
    }
}

/// The memory readings of one pass: RAM and swap usage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryMetrics {
    used: MemoryBytes,
    total: MemoryBytes,
    swap_used: MemoryBytes,
    swap_total: MemoryBytes,
}

impl MemoryMetrics {
    /// Gathers the RAM and swap usage of one pass.
    #[must_use]
    pub const fn new(ram: MemoryUsage, swap: MemoryUsage) -> Self {
        Self {
            used: ram.used,
            total: ram.total,
            swap_used: swap.used,
            swap_total: swap.total,
        }
    }

    #[must_use]
    pub(crate) const fn used(&self) -> MemoryBytes {
        self.used
    }

    #[must_use]
    pub(crate) const fn total(&self) -> MemoryBytes {
        self.total
    }

    #[must_use]
    pub(crate) const fn swap_used(&self) -> MemoryBytes {
        self.swap_used
    }

    #[must_use]
    pub(crate) const fn swap_total(&self) -> MemoryBytes {
        self.swap_total
    }
}

/// The network speeds of one pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkMetrics {
    tx: NetworkSpeed,
    rx: NetworkSpeed,
}

impl NetworkMetrics {
    /// Pairs the transmit speed with the receive speed.
    #[must_use]
    pub const fn new(tx: NetworkSpeed, rx: NetworkSpeed) -> Self {
        Self { tx, rx }
    }

    /// The speed data is sent at.
    #[must_use]
    pub const fn tx(&self) -> NetworkSpeed {
        self.tx
    }

    /// The speed data is received at.
    #[must_use]
    pub const fn rx(&self) -> NetworkSpeed {
        self.rx
    }
}

/// The CPU readings of one pass after normalization: overall usage and each core's.
#[derive(Debug, Clone, PartialEq)]
pub struct CpuMetrics {
    usage: CpuUsage,
    per_core: Vec<CpuUsage>,
}

impl CpuMetrics {
    /// Pairs the overall CPU usage with the usage of each core.
    #[must_use]
    pub const fn new(usage: CpuUsage, per_core: Vec<CpuUsage>) -> Self {
        Self { usage, per_core }
    }

    /// Splits the readings into the overall usage and the usage of each core.
    #[must_use]
    pub fn into_parts(self) -> (CpuUsage, Vec<CpuUsage>) {
        (self.usage, self.per_core)
    }
}

/// What sysinfo's `System` reports in one pass: CPU and memory usage.
#[derive(Debug, Clone, PartialEq)]
pub struct SystemMetrics {
    cpu: CpuMetrics,
    memory: MemoryMetrics,
}

impl SystemMetrics {
    /// Gathers the CPU and memory readings of one pass.
    #[must_use]
    pub const fn new(cpu: CpuMetrics, memory: MemoryMetrics) -> Self {
        Self { cpu, memory }
    }

    #[must_use]
    pub(crate) fn into_parts(self) -> (CpuMetrics, MemoryMetrics) {
        (self.cpu, self.memory)
    }
}

/// What sysinfo's device lists report in one pass: disk space (`Disks`), network traffic
/// (`Networks`) and the sensor temperatures (`Components`).
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceMetrics {
    disks: Vec<DiskMetric>,
    network: NetworkMetrics,
    thermal: ThermalReadings,
}

impl DeviceMetrics {
    /// Gathers the disk, network and temperature readings of one pass.
    #[must_use]
    pub const fn new(
        disks: Vec<DiskMetric>,
        network: NetworkMetrics,
        thermal: ThermalReadings,
    ) -> Self {
        Self {
            disks,
            network,
            thermal,
        }
    }

    #[must_use]
    pub(crate) fn into_parts(self) -> (Vec<DiskMetric>, NetworkMetrics, ThermalReadings) {
        (self.disks, self.network, self.thermal)
    }
}

#[derive(Debug)]
/// Everything `MetricsState::new` needs to build one snapshot.
pub struct CreateMetricsCommand {
    system: SystemMetrics,
    devices: DeviceMetrics,
    config: MetricsConfig,
}

impl CreateMetricsCommand {
    /// Gathers the system and device readings and the configuration they were taken under.
    #[must_use]
    pub const fn new(system: SystemMetrics, devices: DeviceMetrics, config: MetricsConfig) -> Self {
        Self {
            system,
            devices,
            config,
        }
    }

    #[must_use]
    pub(crate) fn into_parts(self) -> (SystemMetrics, DeviceMetrics, MetricsConfig) {
        (self.system, self.devices, self.config)
    }

    /// The speed data is sent at, as the snapshot reports it.
    #[must_use]
    pub const fn network_tx(&self) -> NetworkSpeed {
        self.devices.network.tx()
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl CreateMetricsCommand {
        #[must_use]
        pub(crate) const fn cpu_usage(&self) -> &CpuUsage {
            &self.system.cpu.usage
        }

        #[must_use]
        pub(crate) const fn memory(&self) -> &MemoryMetrics {
            &self.system.memory
        }

        #[must_use]
        pub(crate) const fn memory_used(&self) -> MemoryBytes {
            self.system.memory.used()
        }

        #[must_use]
        pub(crate) const fn network(&self) -> &NetworkMetrics {
            &self.devices.network
        }
    }
}
