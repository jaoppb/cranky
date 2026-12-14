//! Reads the whole battery state out of `UPower`.
use std::sync::Arc;

use cranky_dbus::domain::{
    BusObject, BusType, DBusValue, Destination, Interface, Member, Path, PropertiesMap,
    QualifiedMember,
};
use cranky_dbus::ports::{DbusConnectionError, DbusConnectionPort};
use cranky_events::state::battery::{BatteryDevice, BatteryState};

use crate::domain;

/// The well-known name `UPower` owns on the system bus.
pub(super) const UPOWER: &str = "org.freedesktop.UPower";
const ROOT_PATH: &str = "/org/freedesktop/UPower";
const DISPLAY_PATH: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
const DEVICE_INTERFACE: &str = "org.freedesktop.UPower.Device";

/// The state `UPower` reports now; the absent state when `UPower` is not on the bus, cannot be read
/// or knows no battery.
pub(super) async fn load(conn: &Arc<dyn DbusConnectionPort>) -> BatteryState {
    let Some(display) = read_device(conn, DISPLAY_PATH).await else {
        return BatteryState::default();
    };
    let devices = load_devices(conn).await;
    domain::total(&display, &devices).map_or_else(BatteryState::default, |total| {
        BatteryState::new(total, devices)
    })
}

/// The batteries `UPower` enumerates, ordered by name.
async fn load_devices(conn: &Arc<dyn DbusConnectionPort>) -> Vec<BatteryDevice> {
    let mut devices = Vec::new();
    for path in enumerate_devices(conn).await {
        let Some(props) = read_device(conn, &path).await else {
            continue;
        };
        let name = path.rsplit('/').next().unwrap_or(&path);
        devices.extend(domain::device(name, &props));
    }
    devices.sort_by(|left, right| left.name().cmp(right.name()));
    devices
}

/// The object paths of every device `UPower` knows, empty when it cannot say.
async fn enumerate_devices(conn: &Arc<dyn DbusConnectionPort>) -> Vec<String> {
    let object = upower_object(ROOT_PATH);
    let method = QualifiedMember::new(Interface::new(UPOWER), Member::new("EnumerateDevices"));
    match conn.call_method(&object, &method).await {
        Ok(DBusValue::Array(items)) => items
            .into_iter()
            .filter_map(|item| match item {
                DBusValue::String(path) => Some(path),
                _ => None,
            })
            .collect(),
        Ok(other) => {
            log_unexpected_enumeration(&other);
            Vec::new()
        }
        Err(error) => {
            log_read_failed(ROOT_PATH, &error);
            Vec::new()
        }
    }
}

/// The properties of the device at `path`, `None` when `UPower` cannot be read.
async fn read_device(conn: &Arc<dyn DbusConnectionPort>, path: &str) -> Option<PropertiesMap> {
    let interface = Interface::new(DEVICE_INTERFACE);
    match conn
        .get_all_properties(&upower_object(path), &interface)
        .await
    {
        Ok(props) => Some(props),
        Err(error) => {
            log_read_failed(path, &error);
            None
        }
    }
}

/// The `UPower` object at `path` on the system bus.
fn upower_object(path: &str) -> BusObject {
    BusObject::new(BusType::System, Destination::new(UPOWER), Path::new(path))
}

/// Logs that `UPower` could not be read at `path`, as a note: a machine without `UPower` fails this
/// way on every reload.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_read_failed(path: &str, error: &DbusConnectionError) {
    tracing::debug!("UPower could not be read at {path}: {error}");
}

/// Logs that `EnumerateDevices` answered with something that is not a list of paths.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_unexpected_enumeration(reply: &DBusValue) {
    tracing::warn!("UPower enumerated its devices as {reply:?}, not as a list of paths");
}
