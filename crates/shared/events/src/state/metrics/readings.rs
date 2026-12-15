//! Metric value types, the sensors a temperature is picked from, and the per-interface network
//! rates.
use super::command::NetworkMetrics;
use cranky_config::domain::TemperatureMode;
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;
use std::time::Duration;

/// The CPU load as a percentage.
#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CpuUsage(f32);
impl CpuUsage {
    /// Wraps a percentage as measured.
    #[must_use]
    pub const fn new(val: f32) -> Self {
        Self(val)
    }

    /// The load as a number.
    #[must_use]
    pub const fn value(&self) -> f32 {
        self.0
    }
}

/// A number of bytes of memory or disk space.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryBytes(u64);
impl MemoryBytes {
    /// Wraps a byte count as measured.
    #[must_use]
    pub const fn new(val: u64) -> Self {
        Self(val)
    }
    /// The byte count.
    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }
}

/// A network speed in bytes per second.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkSpeed(u64);
impl NetworkSpeed {
    /// Wraps a speed as measured.
    #[must_use]
    pub const fn new(val: u64) -> Self {
        Self(val)
    }
    /// The speed in bytes per second.
    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }
}

/// A temperature in the configured scale.
#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Temperature(f32);
impl Temperature {
    /// Wraps a temperature as converted to the configured scale.
    #[must_use]
    pub const fn new(val: f32) -> Self {
        Self(val)
    }

    /// A reading of `celsius` degrees Celsius expressed in `mode`'s scale, or `None` when
    /// `mode` is `Disabled`.
    #[must_use]
    pub(crate) fn from_celsius(celsius: f32, mode: &TemperatureMode) -> Option<Self> {
        match mode {
            TemperatureMode::Celsius => Some(Self(celsius)),
            TemperatureMode::Fahrenheit => Some(Self(celsius * 9.0 / 5.0 + 32.0)),
            TemperatureMode::Disabled => None,
        }
    }
}

/// The name of a disk.
#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskName(String);
impl DiskName {
    /// Wraps a disk name as reported.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    /// The disk name as reported.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The path a disk is mounted at.
#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MountPoint(String);
impl MountPoint {
    /// Wraps a mount point as reported.
    #[must_use]
    pub fn new(mount_point: impl Into<String>) -> Self {
        Self(mount_point.into())
    }

    /// The mount point as reported.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One disk with where it is mounted and how full it is.
#[derive(Default, Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiskMetric {
    name: DiskName,
    mount_point: MountPoint,
    total_bytes: MemoryBytes,
    available_bytes: MemoryBytes,
    used_bytes: MemoryBytes,
}

/// How a disk's space splits: its total size, the bytes still available and the bytes used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskSpace {
    total: MemoryBytes,
    available: MemoryBytes,
    used: MemoryBytes,
}

impl DiskSpace {
    /// Gathers the total, available and used bytes of a disk.
    #[must_use]
    pub const fn new(total: MemoryBytes, available: MemoryBytes, used: MemoryBytes) -> Self {
        Self {
            total,
            available,
            used,
        }
    }
}

impl DiskMetric {
    /// Describes a disk by its name, mount point and space.
    #[must_use]
    pub const fn new(name: DiskName, mount_point: MountPoint, space: DiskSpace) -> Self {
        Self {
            name,
            mount_point,
            total_bytes: space.total,
            available_bytes: space.available,
            used_bytes: space.used,
        }
    }

    /// The disk's name.
    #[must_use]
    pub const fn name(&self) -> &DiskName {
        &self.name
    }

    /// The path the disk is mounted at.
    #[must_use]
    pub const fn mount_point(&self) -> &MountPoint {
        &self.mount_point
    }
}

/// The labels (sysinfo's `"{chip} {channel}"`) of the CPU package sensors the temperature
/// falls back to when no sensor is configured, the most precise first.
const CPU_PACKAGE_LABELS: [&str; 5] = [
    "k10temp Tdie",
    "k10temp Tctl",
    "zenpower Tdie",
    "coretemp Package id 0",
    "cpu_thermal temp1",
];

/// The readings, in degrees Celsius, a working sensor can report; anything outside is a
/// placeholder such as -128 °C or 255 °C.
const PLAUSIBLE_CELSIUS: RangeInclusive<f32> = -40.0..=150.0;

/// One sensor as sysinfo reports it: its label and its reading in degrees Celsius, if any.
#[derive(Debug, Clone, PartialEq)]
pub struct RawSensor {
    label: String,
    celsius: Option<f32>,
}

impl RawSensor {
    /// Pairs a sensor label with its reading in degrees Celsius, when it gave one.
    #[must_use]
    pub fn new(label: impl Into<String>, celsius: Option<f32>) -> Self {
        Self {
            label: label.into(),
            celsius,
        }
    }

    /// The label and reading of this sensor when the reading is plausible.
    fn plausible(self) -> Option<(String, f32)> {
        let celsius = self
            .celsius
            .filter(|reading| PLAUSIBLE_CELSIUS.contains(reading))?;
        Some((self.label, celsius))
    }
}

/// One plausible sensor reading in the configured scale, as scripts see it in
/// `signals.metrics.sensors`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SensorReading {
    label: String,
    temperature: Temperature,
}

impl SensorReading {}

/// The temperature readings of one pass: the one the bar shows and every plausible sensor.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct ThermalReadings {
    selected: Option<Temperature>,
    sensors: Vec<SensorReading>,
}

impl ThermalReadings {
    /// Keeps the plausible readings of `raw` in `mode`'s scale and selects the one whose label
    /// equals `choice` (ignoring case), or the first CPU package sensor when `choice` is unset.
    /// Nothing is selected when that sensor is missing or `mode` is `Disabled`, so unrelated
    /// sensors never stand in for it.
    #[must_use]
    pub fn from_sensors(
        raw: impl IntoIterator<Item = RawSensor>,
        choice: Option<&str>,
        mode: &TemperatureMode,
    ) -> Self {
        let plausible: Vec<(String, f32)> =
            raw.into_iter().filter_map(RawSensor::plausible).collect();
        let selected =
            select(&plausible, choice).and_then(|celsius| Temperature::from_celsius(celsius, mode));
        let sensors = plausible
            .into_iter()
            .filter_map(|(label, celsius)| {
                let temperature = Temperature::from_celsius(celsius, mode)?;
                Some(SensorReading { label, temperature })
            })
            .collect();
        Self { selected, sensors }
    }

    /// Splits the readings into the selected temperature and every plausible sensor.
    #[must_use]
    pub fn into_parts(self) -> (Option<Temperature>, Vec<SensorReading>) {
        (self.selected, self.sensors)
    }
}

/// The reading of the sensor labelled `choice`, or of the first CPU package sensor present
/// when `choice` is unset.
fn select(plausible: &[(String, f32)], choice: Option<&str>) -> Option<f32> {
    let find = |wanted: &str| {
        plausible
            .iter()
            .find(|(label, _)| label.trim().eq_ignore_ascii_case(wanted.trim()))
            .map(|&(_, celsius)| celsius)
    };
    choice.map_or_else(
        || CPU_PACKAGE_LABELS.iter().find_map(|wanted| find(wanted)),
        find,
    )
}

/// Whether an interface is backed by hardware or made up by the kernel (loopback, bridges,
/// container pairs, tunnels), whose traffic already crosses a physical one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// An interface backed by hardware.
    Physical,
    /// An interface the kernel made up, such as a loopback, a bridge or a tunnel.
    Virtual,
}

/// The bytes one interface sent and received since the previous sample.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceTraffic {
    name: String,
    link: Link,
    sent: u64,
    received: u64,
}

impl InterfaceTraffic {
    /// Records the bytes an interface sent and received, and which kind of link it is.
    #[must_use]
    pub fn new(name: impl Into<String>, link: Link, (sent, received): (u64, u64)) -> Self {
        Self {
            name: name.into(),
            link,
            sent,
            received,
        }
    }

    /// Whether this interface counts: it is one of `listed` when the user listed interfaces,
    /// otherwise it is physical.
    pub(super) fn counts(&self, listed: Option<&[String]>) -> bool {
        listed.map_or(self.link == Link::Physical, |names| {
            names.contains(&self.name)
        })
    }
}

impl InterfaceTraffic {
    /// The interface's name.
    pub(super) fn name(&self) -> &str {
        &self.name
    }

    /// The bytes it sent and received since the previous sample.
    pub(super) const fn bytes(&self) -> (u64, u64) {
        (self.sent, self.received)
    }
}

/// The bytes per second the counted interfaces of `traffic` sent and received over `elapsed`,
/// each total saturating at `u64::MAX`.
#[must_use]
pub fn network_rates(
    traffic: impl IntoIterator<Item = InterfaceTraffic>,
    listed: Option<&[String]>,
    elapsed: Duration,
) -> NetworkMetrics {
    let (sent, received) = traffic
        .into_iter()
        .filter(|interface| interface.counts(listed))
        .fold((0_u64, 0_u64), |(sent, received), interface| {
            (
                sent.saturating_add(interface.sent),
                received.saturating_add(interface.received),
            )
        });
    NetworkMetrics::new(
        NetworkSpeed::new(per_second(sent, elapsed)),
        NetworkSpeed::new(per_second(received, elapsed)),
    )
}

/// `bytes` moved over `elapsed` as bytes per second, 0 when no time elapsed and `u64::MAX`
/// when the rate does not fit.
pub(super) fn per_second(bytes: u64, elapsed: Duration) -> u64 {
    u128::from(bytes)
        .saturating_mul(1_000_000)
        .checked_div(elapsed.as_micros())
        .map_or(0, |rate| u64::try_from(rate).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests_types {
    use super::*;

    #[test]
    fn test_disk_metric_keeps_total_available_and_used_apart() {
        let disk = DiskMetric::new(
            DiskName::new("nvme1"),
            MountPoint::new("/data"),
            DiskSpace::new(
                MemoryBytes::new(1000),
                MemoryBytes::new(250),
                MemoryBytes::new(750),
            ),
        );
        assert_eq!(
            serde_json::to_value(disk).unwrap(),
            serde_json::json!({
                "name": "nvme1",
                "mount_point": "/data",
                "total_bytes": 1000,
                "available_bytes": 250,
                "used_bytes": 750,
            })
        );
    }
}

#[cfg(test)]
mod tests_sensors {
    use super::*;

    /// The readings of `sensors` in `mode`, with nothing chosen.
    fn readings(sensors: &[(&str, Option<f32>)], mode: &TemperatureMode) -> ThermalReadings {
        let raw = sensors
            .iter()
            .map(|&(label, celsius)| RawSensor::new(label, celsius));
        ThermalReadings::from_sensors(raw, None, mode)
    }

    /// The selected reading, in degrees Celsius, of `sensors` for `choice`.
    fn selected(sensors: &[(&str, Option<f32>)], choice: Option<&str>) -> Option<Temperature> {
        let raw = sensors
            .iter()
            .map(|&(label, celsius)| RawSensor::new(label, celsius));
        ThermalReadings::from_sensors(raw, choice, &TemperatureMode::Celsius)
            .into_parts()
            .0
    }

    /// A machine with a GPU, an `NVMe` drive, an ACPI zone and an AMD CPU, all reading sensibly.
    const AMD_DESKTOP: [(&str, Option<f32>); 4] = [
        ("amdgpu edge", Some(70.0)),
        ("nvme Composite", Some(35.0)),
        ("acpitz temp1", Some(20.0)),
        ("k10temp Tctl", Some(55.0)),
    ];

    #[test]
    fn test_without_a_choice_the_cpu_package_sensor_is_selected_not_an_average() {
        assert_eq!(selected(&AMD_DESKTOP, None), Some(Temperature::new(55.0)));
        let intel = [
            ("nvme Composite", Some(35.0)),
            ("coretemp Package id 0", Some(61.0)),
        ];
        assert_eq!(selected(&intel, None), Some(Temperature::new(61.0)));
    }

    #[test]
    fn test_tdie_is_preferred_over_tctl() {
        let ryzen = [("k10temp Tctl", Some(75.0)), ("k10temp Tdie", Some(48.0))];
        assert_eq!(selected(&ryzen, None), Some(Temperature::new(48.0)));
    }

    #[test]
    fn test_without_a_cpu_sensor_nothing_is_selected() {
        let no_cpu = [("nvme Composite", Some(35.0)), ("amdgpu edge", Some(70.0))];
        assert_eq!(selected(&no_cpu, None), None);
        assert_eq!(selected(&[], None), None);
    }

    #[test]
    fn test_the_chosen_label_matches_exactly_ignoring_case() {
        let gpu = selected(&AMD_DESKTOP, Some("AMDGPU EDGE"));
        assert_eq!(gpu, Some(Temperature::new(70.0)));
        assert_eq!(selected(&AMD_DESKTOP, Some("amdgpu")), None);
        assert_eq!(selected(&AMD_DESKTOP, Some("missing temp1")), None);
    }

    #[test]
    fn test_placeholder_and_non_finite_readings_are_dropped() {
        for bogus in [
            -128.0,
            -40.5,
            150.5,
            255.0,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ] {
            let sensors = [("k10temp Tctl", Some(bogus)), ("nvme Composite", None)];
            let kept = readings(&sensors, &TemperatureMode::Celsius);
            assert_eq!(kept, ThermalReadings::default(), "{bogus}");
        }
    }

    #[test]
    fn test_readings_at_the_edges_of_the_plausible_range_are_kept() {
        let edges = [
            ("k10temp Tctl", Some(-40.0)),
            ("nvme Composite", Some(150.0)),
        ];
        assert_eq!(selected(&edges, None), Some(Temperature::new(-40.0)));
        assert_eq!(
            selected(&edges, Some("nvme Composite")),
            Some(Temperature::new(150.0))
        );
    }

    #[test]
    fn test_every_plausible_sensor_is_listed_in_the_configured_scale() {
        let mut sensors = AMD_DESKTOP.to_vec();
        sensors.push(("acpitz temp2", Some(-128.0)));
        let (selected, listed) = readings(&sensors, &TemperatureMode::Fahrenheit).into_parts();
        assert_eq!(selected, Some(Temperature::new(131.0)));
        let expected = [
            ("amdgpu edge", 158.0),
            ("nvme Composite", 95.0),
            ("acpitz temp1", 68.0),
            ("k10temp Tctl", 131.0),
        ]
        .map(|(label, degrees)| SensorReading::new(label, Temperature::new(degrees)));
        assert_eq!(listed, expected.to_vec());
        let json = serde_json::to_value(&listed[0]).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "label": "amdgpu edge", "temperature": 158.0 })
        );
    }

    #[test]
    fn test_disabled_selects_and_lists_nothing() {
        let none = readings(&AMD_DESKTOP, &TemperatureMode::Disabled);
        assert_eq!(none, ThermalReadings::default());
    }
}

#[cfg(test)]
mod tests_network {
    use super::*;

    /// The `(sent, received)` rates of `traffic` over `elapsed`, counting `listed`.
    fn rates(
        traffic: &[InterfaceTraffic],
        listed: Option<&[String]>,
        elapsed: Duration,
    ) -> (u64, u64) {
        let metrics = network_rates(traffic.iter().cloned(), listed, elapsed);
        (metrics.tx().value(), metrics.rx().value())
    }

    /// A Wi-Fi card, the loopback and a container bridge that relays some of the Wi-Fi traffic.
    fn laptop() -> [InterfaceTraffic; 3] {
        [
            InterfaceTraffic::new("wlan0", Link::Physical, (1000, 4000)),
            InterfaceTraffic::new("lo", Link::Virtual, (50_000, 50_000)),
            InterfaceTraffic::new("docker0", Link::Virtual, (300, 700)),
        ]
    }

    #[test]
    fn test_only_physical_interfaces_count_by_default() {
        let second = Duration::from_secs(1);
        assert_eq!(rates(&laptop(), None, second), (1000, 4000));
    }

    #[test]
    fn test_listed_interfaces_replace_the_default_filter() {
        let listed = ["docker0".to_string(), "lo".to_string()];
        let second = Duration::from_secs(1);
        assert_eq!(rates(&laptop(), Some(&listed), second), (50_300, 50_700));
        let unknown = ["eth9".to_string()];
        assert_eq!(rates(&laptop(), Some(&unknown), second), (0, 0));
    }

    #[test]
    fn test_rates_divide_by_the_elapsed_time() {
        let laptop = laptop();
        assert_eq!(
            rates(&laptop, None, Duration::from_millis(500)),
            (2000, 8000)
        );
        assert_eq!(rates(&laptop, None, Duration::from_secs(4)), (250, 1000));
        assert_eq!(
            rates(&laptop, None, Duration::from_millis(1250)),
            (800, 3200)
        );
    }

    #[test]
    fn test_no_elapsed_time_gives_zero_and_huge_rates_saturate() {
        assert_eq!(rates(&laptop(), None, Duration::ZERO), (0, 0));
        let flood = [
            InterfaceTraffic::new("eth0", Link::Physical, (u64::MAX, 1)),
            InterfaceTraffic::new("eth1", Link::Physical, (1, 2)),
        ];
        let tiny = Duration::from_micros(1);
        assert_eq!(rates(&flood, None, tiny), (u64::MAX, 3_000_000));
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl Temperature {
        #[must_use]
        pub(crate) const fn value(&self) -> f32 {
            self.0
        }
    }

    impl SensorReading {
        #[must_use]
        pub(crate) fn new(label: impl Into<String>, temperature: Temperature) -> Self {
            Self {
                label: label.into(),
                temperature,
            }
        }
    }
}
