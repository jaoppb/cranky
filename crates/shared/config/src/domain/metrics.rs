//! The `[metrics]` table of `config.toml`: which readings to take, in which unit, and how
//! often.
use serde::{Deserialize, Serialize};

/// How the CPU reading is taken.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum CpuMode {
    /// The load as a percentage of the whole machine, 0 to 100.
    #[serde(rename = "percentage_0_100")]
    #[default]
    Percentage0to100,
    /// The load as a percentage of one core, so it can pass 100 on several cores.
    #[serde(rename = "percentage_nproc")]
    PercentageNproc,
    /// The CPU is not read.
    #[serde(rename = "disabled")]
    Disabled,
}

#[derive(Default, Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum MemoryMode {
    #[serde(rename = "absolute")]
    Absolute,
    #[serde(rename = "percentual")]
    #[default]
    Percentual,
    #[serde(rename = "disabled")]
    Disabled,
}

/// How the network reading is taken.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum NetworkMode {
    /// Both the transmit and the receive speed are read.
    #[serde(rename = "tx_rx")]
    TxRx,
    /// The network is not read.
    #[serde(rename = "disabled")]
    Disabled,
}

/// The unit the temperature reading is in.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum TemperatureMode {
    /// Degrees Celsius.
    #[serde(rename = "celsius")]
    Celsius,
    /// Degrees Fahrenheit.
    #[serde(rename = "fahrenheit")]
    Fahrenheit,
    /// The temperature is not read.
    #[serde(rename = "disabled")]
    Disabled,
}

/// How the disk reading is expressed.
#[derive(Default, Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum DiskMode {
    /// Bytes used and total.
    #[serde(rename = "absolute")]
    Absolute,
    /// The share of the disk in use, as a percentage.
    #[serde(rename = "percentual")]
    #[default]
    Percentual,
    /// The disk is not read.
    #[serde(rename = "disabled")]
    Disabled,
}

/// Which top-process list a script shows first.
#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ProcessSort {
    /// The processes using the most CPU.
    #[serde(rename = "cpu")]
    #[default]
    Cpu,
    /// The processes holding the most resident memory.
    #[serde(rename = "memory")]
    Memory,
}

/// How many processes each top list holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessLimit(usize);

impl ProcessLimit {
    /// The number of processes.
    #[must_use]
    pub const fn value(self) -> usize {
        self.0
    }
}

/// How often the metrics are sampled, in milliseconds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateInterval(u64);

impl UpdateInterval {
    /// The interval in milliseconds.
    #[must_use]
    pub const fn value(&self) -> u64 {
        self.0
    }
}

/// The `[metrics]` table: which readings the sampler takes and how often.
///
/// It also holds the unit each reading is shown in (the bundled widget scripts apply the memory
/// swap and disk modes) and the sampling interval in
/// milliseconds (1000 by default). Network, temperature and disk are off unless set. The
/// temperature is the sensor labelled `temperature_sensor`, or the CPU package sensor when unset;
/// the network rates count the `network_interfaces`, or every physical interface when unset;
/// the widgets show the disk mounted on `disk_mount` (`/` by default). While a module watches
/// processes, each top list holds `process_limit` processes (8 by default) and `process_sort`
/// picks the list shown first.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MetricsConfig {
    #[serde(default)]
    cpu: CpuMode,
    #[serde(default)]
    memory: MemoryMode,
    #[serde(default)]
    swap: MemoryMode,
    network: Option<NetworkMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    network_interfaces: Option<Vec<String>>,
    temperature: Option<TemperatureMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    temperature_sensor: Option<String>,
    disk: Option<DiskMode>,
    #[serde(default = "default_disk_mount")]
    disk_mount: String,
    #[serde(default = "default_update_interval")]
    update_interval_ms: UpdateInterval,
    #[serde(default = "default_process_limit")]
    process_limit: ProcessLimit,
    #[serde(default)]
    process_sort: ProcessSort,
}

const fn default_process_limit() -> ProcessLimit {
    ProcessLimit(8)
}

const fn default_update_interval() -> UpdateInterval {
    UpdateInterval(1000)
}

fn default_disk_mount() -> String {
    "/".to_string()
}

impl Default for MetricsConfig {
    fn default() -> Self {
        Self {
            cpu: CpuMode::default(),
            memory: MemoryMode::default(),
            swap: MemoryMode::default(),
            network: None,
            network_interfaces: None,
            temperature: None,
            temperature_sensor: None,
            disk: None,
            disk_mount: default_disk_mount(),
            update_interval_ms: default_update_interval(),
            process_limit: default_process_limit(),
            process_sort: ProcessSort::default(),
        }
    }
}

impl MetricsConfig {
    /// How the CPU is read.
    #[must_use]
    pub const fn cpu(&self) -> &CpuMode {
        &self.cpu
    }
    /// How the network is read, or `None` when the table does not say.
    #[must_use]
    pub const fn network(&self) -> Option<&NetworkMode> {
        self.network.as_ref()
    }
    /// The interfaces whose traffic the network rates count, when the user listed them.
    #[must_use]
    pub fn network_interfaces(&self) -> Option<&[String]> {
        self.network_interfaces.as_deref()
    }
    /// The temperature unit, or `None` when the table does not say.
    #[must_use]
    pub const fn temperature(&self) -> Option<&TemperatureMode> {
        self.temperature.as_ref()
    }
    /// The label of the sensor the temperature reads, when the user picked one.
    #[must_use]
    pub fn temperature_sensor(&self) -> Option<&str> {
        self.temperature_sensor.as_deref()
    }
    /// How the disk is read, or `None` when the table does not say.
    #[must_use]
    pub const fn disk(&self) -> Option<&DiskMode> {
        self.disk.as_ref()
    }
    /// How many processes each top list holds while a module watches processes.
    #[must_use]
    pub const fn process_limit(&self) -> ProcessLimit {
        self.process_limit
    }
    /// The top list a script shows first.
    #[must_use]
    pub const fn process_sort(&self) -> ProcessSort {
        self.process_sort
    }
    /// How often the sampler takes a reading.
    #[must_use]
    pub const fn update_interval_ms(&self) -> &UpdateInterval {
        &self.update_interval_ms
    }
}
