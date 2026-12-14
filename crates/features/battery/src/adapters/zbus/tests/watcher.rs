//! How `ZbusBatteryAdapter` loads the batteries `UPower` reports and follows what it signals.
use std::sync::Arc;

use super::fake_bus::{
    BAT0, BAT1, DISPLAY, FakeBus, Feeds, battery, let_tasks_run, props, reaches,
};
use crate::adapters::zbus::ZbusBatteryAdapter;
use cranky_config::domain::Config;
use cranky_dbus::domain::{DBusValue, Destination, NameOwnerChanged};
use cranky_dbus::ports::{DbusConnectionError, DbusConnectionPort, DisconnectedBus};
use cranky_events::signals::SignalHub;
use cranky_events::state::battery::{BatteryState, ChargeState};

/// A bus with one battery at 80 % discharging, which the display device reports too.
fn bus_with_one_battery() -> (Arc<FakeBus>, Feeds) {
    let (bus, feeds) = FakeBus::open();
    bus.set_device(DISPLAY, battery(80.0, 2));
    bus.set_device(BAT0, battery(80.0, 2));
    bus.list(&[BAT0]);
    (Arc::new(bus), feeds)
}

/// Starts the adapter on `bus` with a fresh hub.
async fn started(bus: &Arc<FakeBus>) -> (SignalHub, Result<(), DbusConnectionError>) {
    let conn: Arc<dyn DbusConnectionPort> = bus.clone();
    let hub = SignalHub::new(Config::default());
    let result = ZbusBatteryAdapter::new(conn, &hub).start_watching().await;
    (hub, result)
}

/// The percentage of the total of `state`, if there is one.
fn percentage(state: &BatteryState) -> Option<f64> {
    state
        .total()
        .map(cranky_events::state::battery::BatteryReading::percentage)
}

/// The names of the batteries of `state`.
fn names(state: &BatteryState) -> Vec<String> {
    state
        .devices()
        .iter()
        .map(|device| device.name().to_string())
        .collect()
}

fn name_event(name: &str, old: Option<&str>, new: Option<&str>) -> NameOwnerChanged {
    let owner = |text: Option<&str>| text.map(Destination::new);
    NameOwnerChanged::new(Destination::new(name), owner(old), owner(new))
}

#[test]
fn test_the_batteries_upower_reports_are_published_at_start() {
    cranky_test_utils::block_on(async {
        let (bus, _feeds) = bus_with_one_battery();
        let (hub, result) = started(&bus).await;

        result.unwrap();
        let state = hub.battery_rx().borrow().clone();
        assert!(state.is_present());
        assert_eq!(percentage(&state), Some(80.0));
        assert_eq!(names(&state), ["battery_BAT0"]);
        let reading = state.devices().first().unwrap().reading();
        assert_eq!(reading.state(), ChargeState::Discharging);
    });
}

#[test]
fn test_a_machine_without_a_battery_publishes_the_absent_state() {
    cranky_test_utils::block_on(async {
        let (bus, _feeds) = FakeBus::open();
        let bus = Arc::new(bus);
        bus.set_device(DISPLAY, props(vec![("IsPresent", DBusValue::Bool(false))]));
        bus.list(&[]);

        let (hub, result) = started(&bus).await;

        result.unwrap();
        assert_eq!(*hub.battery_rx().borrow(), BatteryState::default());
    });
}

#[test]
fn test_a_machine_without_upower_stays_absent_and_starts_all_the_same() {
    cranky_test_utils::block_on(async {
        let (bus, _feeds) = FakeBus::open();
        let bus = Arc::new(bus);

        let (hub, result) = started(&bus).await;

        result.unwrap();
        assert!(!hub.battery_rx().borrow().is_present());
    });
}

#[test]
fn test_an_unreachable_system_bus_fails_the_start_and_leaves_the_state_absent() {
    cranky_test_utils::block_on(async {
        let hub = SignalHub::new(Config::default());
        let adapter = ZbusBatteryAdapter::new(Arc::new(DisconnectedBus), &hub);

        let result = adapter.start_watching().await;

        assert!(matches!(
            result,
            Err(DbusConnectionError::NotInitialized(_))
        ));
        assert!(!hub.battery_rx().borrow().is_present());
    });
}

#[test]
fn test_it_watches_upower_on_the_system_bus_only() {
    cranky_test_utils::block_on(async {
        let (bus, _feeds) = bus_with_one_battery();
        let _started = started(&bus).await;

        let mut subscriptions = bus.subscriptions.lock().unwrap().clone();
        subscriptions.sort();
        let upower = "System Some(\"org.freedesktop.UPower\")";
        assert_eq!(
            subscriptions,
            [
                format!(
                    "{upower} Some(\"org.freedesktop.DBus.Properties\") Some(\"PropertiesChanged\")"
                ),
                format!("{upower} Some(\"org.freedesktop.UPower\") None"),
            ]
        );
    });
}

#[test]
fn test_a_property_change_republishes_the_new_charge() {
    cranky_test_utils::block_on(async {
        let (bus, feeds) = bus_with_one_battery();
        let (hub, _result) = started(&bus).await;
        let mut rx = hub.battery_rx();

        bus.set_device(DISPLAY, battery(79.0, 2));
        bus.set_device(BAT0, battery(79.0, 2));
        feeds.properties.send(()).unwrap();

        assert!(reaches(&mut rx, |state| percentage(state) == Some(79.0)).await);
        let state = rx.borrow().clone();
        assert_eq!(
            state
                .devices()
                .first()
                .map(|device| device.reading().percentage()),
            Some(79.0)
        );
    });
}

#[test]
fn test_a_battery_plugged_in_and_pulled_out_comes_and_goes() {
    cranky_test_utils::block_on(async {
        let (bus, feeds) = bus_with_one_battery();
        let (hub, _result) = started(&bus).await;
        let mut rx = hub.battery_rx();

        bus.set_device(BAT1, battery(50.0, 1));
        bus.list(&[BAT1, BAT0]);
        feeds.upower.send(()).unwrap();
        assert!(
            reaches(&mut rx, |state| names(state)
                == ["battery_BAT0", "battery_BAT1"])
            .await
        );

        bus.list(&[BAT0]);
        feeds.upower.send(()).unwrap();
        assert!(reaches(&mut rx, |state| names(state) == ["battery_BAT0"]).await);
    });
}

#[test]
fn test_devices_that_are_not_batteries_are_left_out() {
    cranky_test_utils::block_on(async {
        let (bus, _feeds) = bus_with_one_battery();
        let line_power = "/org/freedesktop/UPower/devices/line_power_AC";
        bus.set_device(
            line_power,
            props(vec![
                ("Type", DBusValue::Int(1)),
                ("IsPresent", DBusValue::Bool(true)),
            ]),
        );
        bus.list(&[line_power, BAT0]);

        let (hub, _result) = started(&bus).await;

        assert_eq!(names(&hub.battery_rx().borrow()), ["battery_BAT0"]);
    });
}

#[test]
fn test_upower_leaving_and_returning_flips_the_state() {
    cranky_test_utils::block_on(async {
        let (bus, feeds) = bus_with_one_battery();
        let (hub, _result) = started(&bus).await;
        let mut rx = hub.battery_rx();

        bus.devices.lock().unwrap().clear();
        let gone = name_event("org.freedesktop.UPower", Some(":1.4"), None);
        feeds.names.send(gone).unwrap();
        assert!(reaches(&mut rx, |state| !state.is_present()).await);

        bus.set_device(DISPLAY, battery(60.0, 1));
        bus.set_device(BAT0, battery(60.0, 1));
        let back = name_event("org.freedesktop.UPower", None, Some(":1.9"));
        feeds.names.send(back).unwrap();
        assert!(reaches(&mut rx, |state| percentage(state) == Some(60.0)).await);
    });
}

#[test]
fn test_the_names_of_other_services_do_not_reload_it() {
    cranky_test_utils::block_on(async {
        let (bus, feeds) = bus_with_one_battery();
        let (hub, _result) = started(&bus).await;

        bus.set_device(DISPLAY, battery(10.0, 2));
        let other = name_event("org.example.Other", Some(":1.4"), None);
        feeds.names.send(other).unwrap();
        let_tasks_run().await;

        assert_eq!(percentage(&hub.battery_rx().borrow()), Some(80.0));
    });
}

#[test]
fn test_a_reload_that_finds_nothing_new_does_not_wake_the_modules() {
    cranky_test_utils::block_on(async {
        let (bus, feeds) = bus_with_one_battery();
        let (hub, _result) = started(&bus).await;
        let mut rx = hub.battery_rx();
        rx.borrow_and_update();

        feeds.properties.send(()).unwrap();
        let_tasks_run().await;

        assert!(!rx.has_changed().unwrap());
    });
}
