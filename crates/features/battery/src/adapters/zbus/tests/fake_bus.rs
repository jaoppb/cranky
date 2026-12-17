//! A scripted system bus for the `UPower` adapter tests, and the helpers they share.
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::{mpsc, watch};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::UnboundedReceiverStream;

use cranky_dbus::domain::{
    BusObject, BusType, DBusSubscription, DBusValue, Destination, Interface, MethodCall,
    NameChangedStream, NameOwnerChanged, Path, PropertiesMap, PropertyChangedStream, PropertyName,
    QualifiedMember, SignalStream,
};
use cranky_dbus::ports::{DbusConnectionError, DbusConnectionPort};
use cranky_events::state::battery::BatteryState;

pub(super) const DISPLAY: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
pub(super) const BAT0: &str = "/org/freedesktop/UPower/devices/battery_BAT0";
pub(super) const BAT1: &str = "/org/freedesktop/UPower/devices/battery_BAT1";

/// A system bus that answers from canned `UPower` devices and records every request it gets.
#[derive(Default)]
pub(super) struct FakeBus {
    /// The `GetAll` answer per object path; a path missing here makes it fail.
    pub(super) devices: Mutex<HashMap<String, PropertiesMap>>,
    /// What `EnumerateDevices` lists; `None` makes it fail.
    pub(super) listed: Mutex<Option<Vec<String>>>,
    /// The signal stream per interface asked for; an interface missing here makes it fail.
    pub(super) signals: Mutex<HashMap<String, mpsc::UnboundedReceiver<()>>>,
    /// The `NameOwnerChanged` stream; `None` makes the subscription fail.
    pub(super) name_changes: Mutex<Option<mpsc::UnboundedReceiver<NameOwnerChanged>>>,
    /// Every signal subscription, as `bus destination interface member`.
    pub(super) subscriptions: Mutex<Vec<String>>,
}

/// The senders that feed the streams of a [`FakeBus`].
pub(super) struct Feeds {
    pub(super) names: mpsc::UnboundedSender<NameOwnerChanged>,
    pub(super) properties: mpsc::UnboundedSender<()>,
    pub(super) upower: mpsc::UnboundedSender<()>,
}

impl FakeBus {
    /// A bus whose three streams are open, and the senders that feed them.
    pub(super) fn open() -> (Self, Feeds) {
        let bus = Self::default();
        let (names, name_receiver) = mpsc::unbounded_channel();
        *bus.name_changes.lock().unwrap() = Some(name_receiver);
        let (properties, property_receiver) = mpsc::unbounded_channel();
        let (upower, upower_receiver) = mpsc::unbounded_channel();
        let mut signals = bus.signals.lock().unwrap();
        signals.insert("org.freedesktop.DBus.Properties".into(), property_receiver);
        signals.insert("org.freedesktop.UPower".into(), upower_receiver);
        drop(signals);
        (
            bus,
            Feeds {
                names,
                properties,
                upower,
            },
        )
    }

    /// Makes `path` answer `GetAll` with `props`.
    pub(super) fn set_device(&self, path: &str, props: PropertiesMap) {
        self.devices.lock().unwrap().insert(path.into(), props);
    }

    /// Makes `EnumerateDevices` list `paths`.
    pub(super) fn list(&self, paths: &[&str]) {
        let paths = paths.iter().map(ToString::to_string).collect();
        *self.listed.lock().unwrap() = Some(paths);
    }
}

#[async_trait]
impl DbusConnectionPort for FakeBus {
    async fn call_method(
        &self,
        object: &BusObject,
        _method: &QualifiedMember,
    ) -> Result<DBusValue, DbusConnectionError> {
        let listed = self.listed.lock().unwrap().clone();
        let paths = listed.ok_or_else(|| DbusConnectionError::NotInitialized(object.bus()))?;
        Ok(DBusValue::Array(
            paths.into_iter().map(DBusValue::String).collect(),
        ))
    }

    async fn call(
        &self,
        object: &BusObject,
        _call: &MethodCall,
    ) -> Result<DBusValue, DbusConnectionError> {
        Err(DbusConnectionError::NotInitialized(object.bus()))
    }

    async fn get_all_properties(
        &self,
        object: &BusObject,
        _interface: &Interface,
    ) -> Result<PropertiesMap, DbusConnectionError> {
        let found = self
            .devices
            .lock()
            .unwrap()
            .get(object.path().as_str())
            .cloned();
        found.ok_or_else(|| DbusConnectionError::MethodCallFailed("no such device".into()))
    }

    async fn subscribe_properties_changed(
        &self,
        object: &BusObject,
    ) -> Result<PropertyChangedStream, DbusConnectionError> {
        Err(DbusConnectionError::NotInitialized(object.bus()))
    }

    async fn list_names(&self, bus: BusType) -> Result<Vec<Destination>, DbusConnectionError> {
        Err(DbusConnectionError::NotInitialized(bus))
    }

    async fn subscribe_name_changes(
        &self,
        bus: BusType,
    ) -> Result<NameChangedStream, DbusConnectionError> {
        let receiver = self.name_changes.lock().unwrap().take();
        let receiver = receiver.ok_or(DbusConnectionError::NotInitialized(bus))?;
        Ok(Box::pin(UnboundedReceiverStream::new(receiver)))
    }

    async fn subscribe_signal(
        &self,
        sub: DBusSubscription,
    ) -> Result<SignalStream, DbusConnectionError> {
        let interface = sub
            .interface()
            .map(|interface| interface.as_str().to_string());
        let destination = sub.destination().map(|name| name.as_str().to_string());
        let member = sub.member().map(|member| member.as_str().to_string());
        self.subscriptions.lock().unwrap().push(format!(
            "{:?} {destination:?} {interface:?} {member:?}",
            sub.bus()
        ));
        let receiver = interface.and_then(|name| self.signals.lock().unwrap().remove(&name));
        let receiver =
            receiver.ok_or_else(|| DbusConnectionError::SubscriptionFailed("no".into()))?;
        let stream = UnboundedReceiverStream::new(receiver).map(|()| {
            (
                Path::new("/"),
                cranky_dbus::domain::Member::new("Any"),
                DBusValue::Null,
            )
        });
        Ok(Box::pin(stream))
    }
}

/// A property map holding `entries`.
pub(super) fn props(entries: Vec<(&str, DBusValue)>) -> PropertiesMap {
    let map = entries
        .into_iter()
        .map(|(name, value)| (PropertyName::new(name), value));
    PropertiesMap::new(map.collect())
}

/// The properties of a present battery at `percentage` percent, in the `UPower` state `state`.
pub(super) fn battery(percentage: f64, state: i64) -> PropertiesMap {
    props(vec![
        ("Type", DBusValue::Int(2)),
        ("IsPresent", DBusValue::Bool(true)),
        ("Percentage", DBusValue::Float(percentage)),
        ("State", DBusValue::Int(state)),
    ])
}

/// Waits up to five seconds for the published battery state to satisfy `wanted`.
pub(super) async fn reaches(
    rx: &mut watch::Receiver<BatteryState>,
    wanted: impl Fn(&BatteryState) -> bool + Sync,
) -> bool {
    let wait = async {
        while !wanted(&rx.borrow_and_update()) {
            rx.changed().await.unwrap();
        }
    };
    tokio::time::timeout(Duration::from_secs(5), wait)
        .await
        .is_ok()
}

/// Lets every spawned task run until it waits on something, on the single-threaded test
/// runtime.
pub(super) async fn let_tasks_run() {
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}
