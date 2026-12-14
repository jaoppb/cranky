//! The `UPower` adapter (`crates/features/battery/`) against a fake `UPower` on the private bus, which
//! stands in for the system bus.

pub mod upower;

use crate::cases::{Case, case};
use crate::support::{Context, Outcome, ensure, ensure_eq, within};
use cranky_battery::adapters::zbus::ZbusBatteryAdapter;
use cranky_config::domain::Config;
use cranky_dbus::adapters::connection::ZbusConnectionAdapter;
use cranky_events::signals::SignalHub;
use cranky_events::state::battery::{BatteryDevice, BatteryState};
use std::sync::Arc;
use tokio::sync::watch;
use upower::UPowerService;

pub(crate) fn cases() -> Vec<Case> {
    vec![
        case!(battery::publishes_the_batteries_upower_reports),
        case!(battery::follows_a_charge_change),
        case!(battery::follows_a_battery_plugged_in),
        case!(battery::is_absent_without_upower_and_follows_it_arriving),
    ]
}

/// A hub fed by an adapter that watches the private bus.
async fn watching() -> Outcome<SignalHub> {
    let connection = ZbusConnectionAdapter::new().connect().await;
    let hub = SignalHub::new(Config::default());
    ZbusBatteryAdapter::new(Arc::new(connection), &hub)
        .start_watching()
        .await
        .context("start watching UPower")?;
    Ok(hub)
}

/// Waits until the battery state of `rx` satisfies `wanted`.
async fn until(
    what: &str,
    rx: &mut watch::Receiver<BatteryState>,
    wanted: impl Fn(&BatteryState) -> bool + Sync,
) -> Outcome {
    let wait = async {
        while !wanted(&rx.borrow_and_update()) {
            rx.changed().await.context("the hub is gone")?;
        }
        Ok(())
    };
    within(what, wait).await?
}

/// The percentage of everything together, if there is a battery.
fn total(state: &BatteryState) -> Option<f64> {
    state
        .total()
        .map(cranky_events::state::battery::BatteryReading::percentage)
}

async fn publishes_the_batteries_upower_reports() -> Outcome {
    let _upower = UPowerService::start(80.0).await?;
    let hub = watching().await?;

    let state = hub.battery_rx().borrow().clone();
    ensure_eq("the total", &total(&state), &Some(80.0))?;
    let names: Vec<&str> = state.devices().iter().map(BatteryDevice::name).collect();
    ensure_eq("the batteries", &names, &vec!["battery_BAT0"])?;
    let total = state.total().context("a total")?;
    ensure_eq("the time left", &total.time_to_empty(), &Some(5400))?;
    ensure_eq("the power", &total.power_draw_w(), &7.5)?;
    ensure_eq("the health", &total.health_pct(), &Some(88.0))
}

async fn follows_a_charge_change() -> Outcome {
    let upower = UPowerService::start(80.0).await?;
    let hub = watching().await?;
    let mut rx = hub.battery_rx();

    upower.discharge_to(42.0).await?;

    until("the new charge", &mut rx, |state| {
        total(state) == Some(42.0)
    })
    .await
}

async fn follows_a_battery_plugged_in() -> Outcome {
    let upower = UPowerService::start(80.0).await?;
    let hub = watching().await?;
    let mut rx = hub.battery_rx();

    upower.plug_in_second_battery(30.0).await?;

    until("the second battery", &mut rx, |state| {
        state.devices().len() == 2
    })
    .await?;
    let state = rx.borrow().clone();
    let second = state.devices().get(1).context("a second battery")?;
    ensure_eq("its name", &second.name(), &"battery_BAT1")?;
    ensure_eq("its charge", &second.reading().percentage(), &30.0)
}

async fn is_absent_without_upower_and_follows_it_arriving() -> Outcome {
    let hub = watching().await?;
    let mut rx = hub.battery_rx();
    ensure(
        || !rx.borrow().is_present(),
        || "a battery without UPower".to_string(),
    )?;

    let _upower = UPowerService::start(64.0).await?;

    until("UPower arriving", &mut rx, |state| {
        total(state) == Some(64.0)
    })
    .await
}
