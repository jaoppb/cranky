//! The `[metrics]` table of `config.toml`: which readings to take, in which unit, and how
//! often.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub(crate) enum CpuMode {
    #[serde(rename = "percentage_0_100")]
    #[default]
    Percentage0to100,
    #[serde(rename = "percentage_nproc")]
    PercentageNproc,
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum NetworkMode {
    #[serde(rename = "tx_rx")]
    TxRx,
    #[serde(rename = "disabled")]
    Disabled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum TemperatureMode {
    #[serde(rename = "celsius")]
    Celsius,
    #[serde(rename = "fahrenheit")]
    Fahrenheit,
    #[serde(rename = "disabled")]
    Disabled,
}

#[derive(Default, Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum DiskMode {
    #[serde(rename = "absolute")]
    Absolute,
    #[serde(rename = "percentual")]
    #[default]
    Percentual,
    #[serde(rename = "disabled")]
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct UpdateInterval(u64);

impl UpdateInterval {
    #[must_use]
    pub(crate) const fn value(&self) -> u64 {
        self.0
    }
}

/// The `[metrics]` table: which readings the sampler takes and how often.
///
/// It also holds the unit each reading is shown in (the bundled widget scripts apply the memory
/// and disk modes; the swap mode reaches scripts but none reads it) and the sampling interval in
/// milliseconds (1000 by default). Network, temperature and disk are off unless set. The
/// temperature is the sensor labelled `temperature_sensor`, or the CPU package sensor when unset;
/// the network rates count the `network_interfaces`, or every physical interface when unset;
/// the widgets show the disk mounted on `disk_mount` (`/` by default).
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
        }
    }
}

impl MetricsConfig {
    #[must_use]
    pub(crate) const fn cpu(&self) -> &CpuMode {
        &self.cpu
    }
    #[must_use]
    pub(crate) const fn network(&self) -> Option<&NetworkMode> {
        self.network.as_ref()
    }
    /// The interfaces whose traffic the network rates count, when the user listed them.
    #[must_use]
    pub(crate) fn network_interfaces(&self) -> Option<&[String]> {
        self.network_interfaces.as_deref()
    }
    #[must_use]
    pub(crate) const fn temperature(&self) -> Option<&TemperatureMode> {
        self.temperature.as_ref()
    }
    /// The label of the sensor the temperature reads, when the user picked one.
    #[must_use]
    pub(crate) fn temperature_sensor(&self) -> Option<&str> {
        self.temperature_sensor.as_deref()
    }
    #[must_use]
    pub(crate) const fn disk(&self) -> Option<&DiskMode> {
        self.disk.as_ref()
    }
    #[must_use]
    pub(crate) const fn update_interval_ms(&self) -> &UpdateInterval {
        &self.update_interval_ms
    }
}
