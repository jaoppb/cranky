//! Picking the temperature to show from the machine's sensors: which readings are plausible,
//! which sensor stands for the CPU, and the per-sensor list scripts receive.
use super::config::TemperatureMode;
use super::types::Temperature;
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;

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
pub(crate) struct RawSensor {
    label: String,
    celsius: Option<f32>,
}

impl RawSensor {
    #[must_use]
    pub(crate) fn new(label: impl Into<String>, celsius: Option<f32>) -> Self {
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
pub(crate) struct SensorReading {
    label: String,
    temperature: Temperature,
}

impl SensorReading {
    #[cfg(test)]
    #[must_use]
    pub(crate) fn new(label: impl Into<String>, temperature: Temperature) -> Self {
        Self {
            label: label.into(),
            temperature,
        }
    }
}

/// The temperature readings of one pass: the one the bar shows and every plausible sensor.
#[derive(Default, Debug, Clone, PartialEq)]
pub(crate) struct ThermalReadings {
    selected: Option<Temperature>,
    sensors: Vec<SensorReading>,
}

impl ThermalReadings {
    /// Keeps the plausible readings of `raw` in `mode`'s scale and selects the one whose label
    /// equals `choice` (ignoring case), or the first CPU package sensor when `choice` is unset.
    /// Nothing is selected when that sensor is missing or `mode` is `Disabled`, so unrelated
    /// sensors never stand in for it.
    #[must_use]
    pub(crate) fn from_sensors(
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

    #[must_use]
    pub(crate) fn into_parts(self) -> (Option<Temperature>, Vec<SensorReading>) {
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

#[cfg(test)]
mod tests {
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
