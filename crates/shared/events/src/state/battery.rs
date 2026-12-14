//! The charge of the batteries and what each one is doing, as the hub publishes it to modules.
use serde::ser::SerializeMap;
use serde::{Deserialize, Serialize, Serializer};

/// What a battery is doing, as `UPower` reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ChargeState {
    /// It is taking charge.
    Charging,
    /// It is giving charge away.
    Discharging,
    /// It has no charge left.
    Empty,
    /// It is fully charged.
    Full,
    /// It waits to start charging.
    PendingCharge,
    /// It waits to start discharging.
    PendingDischarge,
    /// The state is not known.
    #[default]
    Unknown,
}

/// The charge of one battery, or of all of them together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct BatteryReading {
    percentage: f64,
    state: ChargeState,
    time_to_empty: Option<u64>,
    time_to_full: Option<u64>,
    power_draw_w: f64,
    health_pct: Option<f64>,
}

impl BatteryReading {
    /// A reading at `percentage` of the charge, in `state`, with nothing else known yet.
    #[must_use]
    pub const fn new(percentage: f64, state: ChargeState) -> Self {
        Self {
            percentage,
            state,
            time_to_empty: None,
            time_to_full: None,
            power_draw_w: 0.0,
            health_pct: None,
        }
    }

    /// Records the seconds left until empty and until full; `None` when unknown.
    #[must_use]
    pub const fn with_times(mut self, to_empty: Option<u64>, to_full: Option<u64>) -> Self {
        self.time_to_empty = to_empty;
        self.time_to_full = to_full;
        self
    }

    /// Records the power the battery gives or takes, in watts, and its health, as a percentage
    /// of the capacity it was designed with.
    #[must_use]
    pub const fn with_power(mut self, draw_w: f64, health_pct: Option<f64>) -> Self {
        self.power_draw_w = draw_w;
        self.health_pct = health_pct;
        self
    }

    /// The charge left, from 0 to 100.
    #[must_use]
    pub const fn percentage(&self) -> f64 {
        self.percentage
    }

    /// What the battery is doing.
    #[must_use]
    pub const fn state(&self) -> ChargeState {
        self.state
    }

    /// The seconds until empty, when `UPower` can tell.
    #[must_use]
    pub const fn time_to_empty(&self) -> Option<u64> {
        self.time_to_empty
    }

    /// The seconds until full, when `UPower` can tell.
    #[must_use]
    pub const fn time_to_full(&self) -> Option<u64> {
        self.time_to_full
    }

    /// The power the battery gives or takes, in watts.
    #[must_use]
    pub const fn power_draw_w(&self) -> f64 {
        self.power_draw_w
    }

    /// The health, as a percentage of the capacity the battery was designed with.
    #[must_use]
    pub const fn health_pct(&self) -> Option<f64> {
        self.health_pct
    }

    fn write_to<M: SerializeMap>(&self, map: &mut M) -> Result<(), M::Error> {
        map.serialize_entry("percentage", &self.percentage)?;
        map.serialize_entry("state", &self.state)?;
        map.serialize_entry("time_to_empty", &self.time_to_empty)?;
        map.serialize_entry("time_to_full", &self.time_to_full)?;
        map.serialize_entry("power_draw_w", &self.power_draw_w)?;
        map.serialize_entry("health_pct", &self.health_pct)
    }
}

/// One battery of the machine with the reading it gave.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatteryDevice {
    name: String,
    #[serde(flatten)]
    reading: BatteryReading,
}

impl BatteryDevice {
    /// The battery called `name` (its `UPower` object name, such as `battery_BAT0`) with `reading`.
    #[must_use]
    pub fn new(name: impl Into<String>, reading: BatteryReading) -> Self {
        Self {
            name: name.into(),
            reading,
        }
    }

    /// The `UPower` object name of the battery.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// What the battery reported.
    #[must_use]
    pub const fn reading(&self) -> &BatteryReading {
        &self.reading
    }
}

/// The batteries of the machine and their total charge, as the hub publishes them; it is absent
/// until a battery is known, and on a machine without one.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BatteryState {
    total: Option<BatteryReading>,
    devices: Vec<BatteryDevice>,
}

impl BatteryState {
    /// The state of a machine whose batteries read `devices`, all together `total`.
    #[must_use]
    pub const fn new(total: BatteryReading, devices: Vec<BatteryDevice>) -> Self {
        Self {
            total: Some(total),
            devices,
        }
    }

    /// Whether the machine has a battery, which is when it has a total.
    #[must_use]
    pub const fn is_present(&self) -> bool {
        self.total.is_some()
    }

    /// All the batteries together, if the machine has any.
    #[must_use]
    pub const fn total(&self) -> Option<&BatteryReading> {
        self.total.as_ref()
    }

    /// Every battery with its own reading.
    #[must_use]
    pub fn devices(&self) -> &[BatteryDevice] {
        &self.devices
    }
}

/// Scripts read it as a table with a `present` flag; the reading of all the batteries sits at its
/// top level, zeroed and `unknown` while there is no battery, so a script never tests for `nil`.
impl Serialize for BatteryState {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("present", &self.is_present())?;
        self.total.clone().unwrap_or_default().write_to(&mut map)?;
        map.serialize_entry("devices", &self.devices)?;
        map.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading() -> BatteryReading {
        BatteryReading::new(54.0, ChargeState::Charging)
            .with_times(None, Some(1800))
            .with_power(12.5, Some(91.0))
    }

    #[test]
    fn test_a_state_with_a_total_is_present_and_the_default_is_not() {
        assert!(BatteryState::new(reading(), Vec::new()).is_present());
        assert!(!BatteryState::default().is_present());
    }

    #[test]
    fn test_a_present_state_serialises_the_total_at_the_top_and_each_battery_beside_it() {
        let device = BatteryDevice::new("battery_BAT0", reading());
        let json = serde_json::to_value(BatteryState::new(reading(), vec![device])).unwrap();
        let expected = serde_json::json!({
            "present": true,
            "percentage": 54.0,
            "state": "charging",
            "time_to_empty": null,
            "time_to_full": 1800,
            "power_draw_w": 12.5,
            "health_pct": 91.0,
            "devices": [{
                "name": "battery_BAT0",
                "percentage": 54.0,
                "state": "charging",
                "time_to_empty": null,
                "time_to_full": 1800,
                "power_draw_w": 12.5,
                "health_pct": 91.0,
            }],
        });
        assert_eq!(json, expected);
    }

    #[test]
    fn test_an_absent_state_serialises_zeroed_with_no_battery() {
        let json = serde_json::to_value(BatteryState::default()).unwrap();
        assert_eq!(json["present"], false);
        assert_eq!(json["percentage"], 0.0);
        assert_eq!(json["state"], "unknown");
        assert_eq!(json["devices"], serde_json::json!([]));
    }

    #[test]
    fn test_every_charge_state_has_its_own_script_name() {
        let names = [
            (ChargeState::Charging, "charging"),
            (ChargeState::Discharging, "discharging"),
            (ChargeState::Empty, "empty"),
            (ChargeState::Full, "full"),
            (ChargeState::PendingCharge, "pending_charge"),
            (ChargeState::PendingDischarge, "pending_discharge"),
            (ChargeState::Unknown, "unknown"),
        ];
        for (state, name) in names {
            assert_eq!(serde_json::to_value(state).unwrap(), name);
        }
    }
}
