//! The brightness of the monitors that have a backlight, as the hub publishes it to modules, and
//! the requests modules send to change it.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The lowest percentage a request can set, so no request turns a screen fully dark.
pub const MIN_PERCENT: u8 = 1;

/// The brightness of one monitor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorBrightness {
    percent: u8,
    device: String,
}

impl MonitorBrightness {
    /// A monitor at `percent` of its maximum brightness, driven by the backlight `device`.
    #[must_use]
    pub fn new(percent: u8, device: impl Into<String>) -> Self {
        Self {
            percent,
            device: device.into(),
        }
    }

    /// The brightness, from 0 to 100.
    #[must_use]
    pub const fn percent(&self) -> u8 {
        self.percent
    }

    /// The name of the backlight device that drives the monitor.
    #[must_use]
    pub fn device(&self) -> &str {
        &self.device
    }
}

/// The monitors that have a controllable brightness, by output name; a monitor without a
/// backlight is absent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(transparent)]
pub struct BrightnessState {
    monitors: BTreeMap<String, MonitorBrightness>,
}

impl BrightnessState {
    /// The state of `monitors`, each under its output name.
    #[must_use]
    pub const fn new(monitors: BTreeMap<String, MonitorBrightness>) -> Self {
        Self { monitors }
    }

    /// The brightness of the output called `monitor`, when it has a backlight.
    #[must_use]
    pub fn get(&self, monitor: &str) -> Option<&MonitorBrightness> {
        self.monitors.get(monitor)
    }

    /// Every monitor with a backlight, by output name.
    #[must_use]
    pub const fn monitors(&self) -> &BTreeMap<String, MonitorBrightness> {
        &self.monitors
    }
}

/// What a script asked to do to the brightness of one monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrightnessRequest {
    monitor: String,
    change: BrightnessChange,
}

/// How a request moves the brightness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrightnessChange {
    /// To this percentage.
    Set(i64),
    /// By this many percentage points, up or down.
    Step(i64),
}

impl BrightnessChange {
    /// The percentage this change leads to from `current`, kept between [`MIN_PERCENT`] and 100.
    #[must_use]
    pub fn target_from(self, current: u8) -> u8 {
        let wanted = match self {
            Self::Set(percent) => percent,
            Self::Step(delta) => i64::from(current).saturating_add(delta),
        };
        let clamped = wanted.clamp(i64::from(MIN_PERCENT), 100);
        u8::try_from(clamped).unwrap_or(MIN_PERCENT)
    }
}

impl BrightnessRequest {
    /// A request to change the brightness of the output `monitor` by `change`.
    #[must_use]
    pub fn new(monitor: impl Into<String>, change: BrightnessChange) -> Self {
        Self {
            monitor: monitor.into(),
            change,
        }
    }

    /// The output the request is for.
    #[must_use]
    pub fn monitor(&self) -> &str {
        &self.monitor
    }

    /// What the request does to the brightness.
    #[must_use]
    pub const fn change(&self) -> BrightnessChange {
        self.change
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_set_goes_to_the_percentage_within_the_limits() {
        assert_eq!(BrightnessChange::Set(40).target_from(90), 40);
        assert_eq!(BrightnessChange::Set(0).target_from(90), MIN_PERCENT);
        assert_eq!(BrightnessChange::Set(-5).target_from(90), MIN_PERCENT);
        assert_eq!(BrightnessChange::Set(250).target_from(10), 100);
    }

    #[test]
    fn test_step_moves_from_the_current_percentage_within_the_limits() {
        assert_eq!(BrightnessChange::Step(5).target_from(50), 55);
        assert_eq!(BrightnessChange::Step(-5).target_from(50), 45);
        assert_eq!(BrightnessChange::Step(-500).target_from(50), MIN_PERCENT);
        assert_eq!(BrightnessChange::Step(500).target_from(50), 100);
        assert_eq!(BrightnessChange::Step(i64::MAX).target_from(50), 100);
    }

    #[test]
    fn test_the_state_serializes_as_a_map_of_output_to_percent_and_device() {
        let state = BrightnessState::new(BTreeMap::from([(
            "eDP-1".to_string(),
            MonitorBrightness::new(70, "amdgpu_bl1"),
        )]));
        let json = serde_json::to_string(&state).unwrap();
        assert_eq!(json, r#"{"eDP-1":{"percent":70,"device":"amdgpu_bl1"}}"#);
        assert_eq!(state.get("eDP-1").map(MonitorBrightness::percent), Some(70));
        assert_eq!(state.get("DP-1"), None);
    }

    #[test]
    fn test_a_request_keeps_its_monitor_and_change() {
        let request = BrightnessRequest::new("eDP-1", BrightnessChange::Step(-5));
        assert_eq!(request.monitor(), "eDP-1");
        assert_eq!(request.change(), BrightnessChange::Step(-5));
    }
}
