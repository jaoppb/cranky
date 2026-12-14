//! Turns the properties `UPower` reports for a device into the readings scripts see.
use cranky_dbus::domain::{DBusValue, PropertiesMap, PropertyName};
use cranky_events::state::battery::{BatteryDevice, BatteryReading, ChargeState};

/// The `Type` `UPower` gives a battery.
const BATTERY_TYPE: i64 = 2;

/// The value of the property `name`, if the device reported it.
fn value<'props>(props: &'props PropertiesMap, name: &str) -> Option<&'props DBusValue> {
    props.get(&PropertyName::new(name))
}

/// The number in the property `name`, whether `UPower` sent it as a double or as an integer.
fn number(props: &PropertiesMap, name: &str) -> Option<f64> {
    match value(props, name)? {
        DBusValue::Float(float) => Some(*float),
        DBusValue::Int(integer) => i32::try_from(*integer).ok().map(f64::from),
        _ => None,
    }
}

/// The seconds in the property `name`; `UPower` sends 0 when it cannot tell, which is `None`.
fn seconds(props: &PropertiesMap, name: &str) -> Option<u64> {
    match value(props, name)? {
        DBusValue::Int(integer) => u64::try_from(*integer).ok().filter(|left| *left > 0),
        _ => None,
    }
}

/// What the `State` property says the battery is doing.
fn charge_state(props: &PropertiesMap) -> ChargeState {
    match value(props, "State") {
        Some(DBusValue::Int(1)) => ChargeState::Charging,
        Some(DBusValue::Int(2)) => ChargeState::Discharging,
        Some(DBusValue::Int(3)) => ChargeState::Empty,
        Some(DBusValue::Int(4)) => ChargeState::Full,
        Some(DBusValue::Int(5)) => ChargeState::PendingCharge,
        Some(DBusValue::Int(6)) => ChargeState::PendingDischarge,
        _ => ChargeState::Unknown,
    }
}

/// Whether the device says it is there: a battery that was pulled out reports `IsPresent` false.
fn is_present(props: &PropertiesMap) -> bool {
    matches!(value(props, "IsPresent"), Some(DBusValue::Bool(true)))
}

/// What the device reports about its charge, power and health.
fn reading(props: &PropertiesMap) -> BatteryReading {
    let percentage = number(props, "Percentage").unwrap_or(0.0);
    let health = number(props, "Capacity").filter(|capacity| *capacity > 0.0);
    BatteryReading::new(percentage, charge_state(props))
        .with_times(seconds(props, "TimeToEmpty"), seconds(props, "TimeToFull"))
        .with_power(number(props, "EnergyRate").unwrap_or(0.0), health)
}

/// The battery called `name` that `props` describes, or `None` when the device is not a battery
/// or is not there.
#[must_use]
pub fn device(name: &str, props: &PropertiesMap) -> Option<BatteryDevice> {
    let is_battery = matches!(value(props, "Type"), Some(DBusValue::Int(BATTERY_TYPE)));
    (is_battery && is_present(props)).then(|| BatteryDevice::new(name, reading(props)))
}

/// All the batteries together as `UPower`'s `DisplayDevice` (`props`) reports them, or `None` when
/// it says there is none. `UPower` gives the display device no health, so the mean of the
/// `devices` stands in for it.
#[must_use]
pub fn total(props: &PropertiesMap, devices: &[BatteryDevice]) -> Option<BatteryReading> {
    if !is_present(props) {
        return None;
    }
    let total = reading(props);
    let health = total.health_pct().or_else(|| mean_health(devices));
    let draw = total.power_draw_w();
    Some(total.with_power(draw, health))
}

/// The mean health of the `devices` that report one.
fn mean_health(devices: &[BatteryDevice]) -> Option<f64> {
    let healths: Vec<f64> = devices
        .iter()
        .filter_map(|device| device.reading().health_pct())
        .collect();
    let count = u32::try_from(healths.len())
        .ok()
        .filter(|count| *count > 0)?;
    Some(healths.iter().sum::<f64>() / f64::from(count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn props(entries: Vec<(&str, DBusValue)>) -> PropertiesMap {
        let map: HashMap<PropertyName, DBusValue> = entries
            .into_iter()
            .map(|(name, value)| (PropertyName::new(name), value))
            .collect();
        PropertiesMap::new(map)
    }

    fn battery(extra: Vec<(&str, DBusValue)>) -> PropertiesMap {
        let mut entries = vec![
            ("Type", DBusValue::Int(2)),
            ("IsPresent", DBusValue::Bool(true)),
            ("Percentage", DBusValue::Float(80.0)),
            ("State", DBusValue::Int(2)),
        ];
        entries.extend(extra);
        props(entries)
    }

    #[test]
    fn test_a_present_battery_reads_all_its_properties() {
        let extra = vec![
            ("TimeToEmpty", DBusValue::Int(3600)),
            ("EnergyRate", DBusValue::Float(7.5)),
            ("Capacity", DBusValue::Float(88.0)),
        ];
        let found = device("battery_BAT0", &battery(extra)).unwrap();
        assert_eq!(found.name(), "battery_BAT0");
        let reading = found.reading();
        assert!((reading.percentage() - 80.0).abs() < f64::EPSILON);
        assert_eq!(reading.state(), ChargeState::Discharging);
        assert_eq!(reading.time_to_empty(), Some(3600));
        assert_eq!(reading.time_to_full(), None);
        assert!((reading.power_draw_w() - 7.5).abs() < f64::EPSILON);
        assert_eq!(reading.health_pct(), Some(88.0));
    }

    #[test]
    fn test_a_device_that_is_not_a_battery_or_not_there_is_no_battery() {
        let line_power = props(vec![
            ("Type", DBusValue::Int(1)),
            ("IsPresent", DBusValue::Bool(true)),
        ]);
        let pulled_out = battery(vec![("IsPresent", DBusValue::Bool(false))]);
        assert!(device("line_power_AC", &line_power).is_none());
        assert!(device("battery_BAT0", &pulled_out).is_none());
    }

    #[test]
    fn test_every_upower_state_number_maps_to_its_charge_state() {
        let expected = [
            (0, ChargeState::Unknown),
            (1, ChargeState::Charging),
            (2, ChargeState::Discharging),
            (3, ChargeState::Empty),
            (4, ChargeState::Full),
            (5, ChargeState::PendingCharge),
            (6, ChargeState::PendingDischarge),
            (9, ChargeState::Unknown),
        ];
        for (number, state) in expected {
            let props = props(vec![("State", DBusValue::Int(number))]);
            assert_eq!(charge_state(&props), state, "{number}");
        }
    }

    #[test]
    fn test_an_unreported_time_or_a_zero_time_is_unknown() {
        let props = props(vec![
            ("TimeToEmpty", DBusValue::Int(0)),
            ("TimeToFull", DBusValue::Int(-5)),
        ]);
        assert_eq!(seconds(&props, "TimeToEmpty"), None);
        assert_eq!(seconds(&props, "TimeToFull"), None);
        assert_eq!(seconds(&props, "Missing"), None);
    }

    #[test]
    fn test_the_total_is_none_without_a_present_display_device() {
        assert!(total(&props(vec![]), &[]).is_none());
        let absent = props(vec![("IsPresent", DBusValue::Bool(false))]);
        assert!(total(&absent, &[]).is_none());
    }

    #[test]
    fn test_the_total_takes_the_mean_health_of_the_batteries() {
        let display = battery(vec![]);
        let devices: Vec<BatteryDevice> = [90.0, 80.0]
            .into_iter()
            .map(|capacity| battery(vec![("Capacity", DBusValue::Float(capacity))]))
            .filter_map(|props| device("battery_BAT", &props))
            .collect();
        let found = total(&display, &devices).unwrap();
        assert_eq!(found.health_pct(), Some(85.0));
        assert_eq!(total(&display, &[]).unwrap().health_pct(), None);
    }

    #[test]
    fn test_integers_stand_in_for_doubles_and_text_does_not() {
        let props = props(vec![
            ("Percentage", DBusValue::Int(42)),
            ("EnergyRate", DBusValue::String("fast".to_string())),
        ]);
        assert_eq!(number(&props, "Percentage"), Some(42.0));
        assert_eq!(number(&props, "EnergyRate"), None);
    }
}
