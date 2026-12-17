//! Turns script `DBus` subscriptions into streams that update the `DBus` state of a channel.

use std::sync::Arc;
use tokio::sync::watch;
use tokio_stream::StreamExt;
use tracing::debug;

use crate::domain::{
    BusObject, DBusState, DBusSubscription, Path, PropertyChangedStream, SignalStream,
};
use crate::ports::{DbusConnectionError, DbusConnectionPort};

/// Turns the subscriptions modules ask for into streams that update a `DBus` state channel.
pub struct DbusSubscriptionManager {
    conn: Arc<dyn DbusConnectionPort>,
    dbus_tx: watch::Sender<DBusState>,
}

impl std::fmt::Debug for DbusSubscriptionManager {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DbusSubscriptionManager")
            .field("dbus_tx", &self.dbus_tx)
            .finish_non_exhaustive()
    }
}

impl DbusSubscriptionManager {
    /// Subscribes through `conn` and publishes what arrives on `dbus_tx`.
    #[must_use]
    pub const fn new(conn: Arc<dyn DbusConnectionPort>, dbus_tx: watch::Sender<DBusState>) -> Self {
        Self { conn, dbus_tx }
    }

    /// Subscribes to `DBus` signals based on the provided subscription specification.
    ///
    /// # Errors
    ///
    /// Returns `DbusConnectionError` if subscribing on the underlying `DBus` connection fails.
    pub async fn subscribe(&self, sub: DBusSubscription) -> Result<(), DbusConnectionError> {
        let is_properties_changed = sub
            .member()
            .is_some_and(|member| member.as_str() == "PropertiesChanged");

        let tx = self.dbus_tx.clone();

        if is_properties_changed && let (Some(dest), Some(path)) = (sub.destination(), sub.path()) {
            let object = BusObject::new(sub.bus(), dest.clone(), path.clone());
            let stream = self.conn.subscribe_properties_changed(&object).await?;
            log_subscribed_to_properties(path);
            tokio::spawn(merge_property_changes(
                stream,
                path.as_str().to_string(),
                tx,
            ));
            return Ok(());
        }

        // Otherwise, generic signal
        let stream = self.conn.subscribe_signal(sub).await?;
        log_subscribed_to_signal();
        tokio::spawn(store_signals(stream, tx));

        Ok(())
    }
}

/// Merges every `PropertiesChanged` of `stream` (sent by the object at `path_str`) into the
/// `DBus` state, each property under `interface.property`.
async fn merge_property_changes(
    mut stream: PropertyChangedStream,
    path_str: String,
    tx: watch::Sender<DBusState>,
) {
    while let Some((iface, changed_props)) = stream.next().await {
        let iface_str = iface.as_str();
        log_properties_changed(&path_str, iface_str);
        let mut properties = tx.borrow().properties().clone();
        for (key, value) in &changed_props {
            let k_str = key.as_str();
            let prop_key = format!("{iface_str}.{k_str}");
            properties.insert(prop_key, value.clone());
        }
        let _ = tx.send(DBusState::new(properties));
    }
}

/// Stores the value of every signal of `stream` in the `DBus` state, under `path.member`.
async fn store_signals(mut stream: SignalStream, tx: watch::Sender<DBusState>) {
    while let Some((path, member, value)) = stream.next().await {
        let path_str = path.as_str();
        let member_str = member.as_str();
        log_signal_received(path_str, member_str);
        let mut properties = tx.borrow().properties().clone();
        let prop_key = format!("{path_str}.{member_str}");
        properties.insert(prop_key, value);
        let _ = tx.send(DBusState::new(properties));
    }
}

/// Logs the `PropertiesChanged` subscription on `path`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_subscribed_to_properties(path: &Path) {
    debug!("Subscribed to DBus PropertiesChanged on {path:?}");
}

/// Logs a generic signal subscription.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_subscribed_to_signal() {
    debug!("Subscribed to generic DBus signal");
}

/// Logs a `PropertiesChanged` received from `path_str` for `iface_str`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_properties_changed(path_str: &str, iface_str: &str) {
    tracing::debug!("Received DBus PropertiesChanged on {path_str:?} for interface {iface_str:?}");
}

/// Logs a generic signal received on `path_str` for `member_str`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_signal_received(path_str: &str, member_str: &str) {
    tracing::debug!("Received generic DBus signal on {path_str:?} for member {member_str:?}");
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use tokio::sync::watch;

    use super::DbusSubscriptionManager;
    use crate::domain::{
        BusObject, BusType, DBusState, DBusSubscription, DBusValue, Destination, Interface, Member,
        NameChangedStream, Path, PropertiesMap, PropertyChangedStream, PropertyName,
        QualifiedMember, SignalStream,
    };
    use crate::ports::{DbusConnectionError, DbusConnectionPort, DisconnectedBus};

    /// A bus that replays canned signals and records what it was asked to subscribe to.
    #[derive(Default)]
    struct ReplayBus {
        watched: Mutex<Vec<BusObject>>,
        signals: Mutex<Vec<DBusSubscription>>,
    }

    fn changed(entries: &[(&str, DBusValue)]) -> (Interface, PropertiesMap) {
        let map = entries
            .iter()
            .map(|(name, value)| (PropertyName::new(*name), value.clone()))
            .collect();
        (Interface::new("org.Player"), PropertiesMap::new(map))
    }

    #[async_trait]
    impl DbusConnectionPort for ReplayBus {
        async fn call_method(
            &self,
            object: &BusObject,
            _method: &QualifiedMember,
        ) -> Result<DBusValue, DbusConnectionError> {
            Err(DbusConnectionError::NotInitialized(object.bus()))
        }

        async fn call(
            &self,
            object: &BusObject,
            _call: &crate::domain::MethodCall,
        ) -> Result<DBusValue, DbusConnectionError> {
            Err(DbusConnectionError::NotInitialized(object.bus()))
        }

        async fn get_all_properties(
            &self,
            object: &BusObject,
            _interface: &Interface,
        ) -> Result<PropertiesMap, DbusConnectionError> {
            Err(DbusConnectionError::NotInitialized(object.bus()))
        }

        async fn subscribe_properties_changed(
            &self,
            object: &BusObject,
        ) -> Result<PropertyChangedStream, DbusConnectionError> {
            self.watched.lock().unwrap().push(object.clone());
            Ok(Box::pin(futures::stream::iter([
                changed(&[("Volume", DBusValue::Int(3))]),
                changed(&[
                    ("Volume", DBusValue::Int(4)),
                    ("Title", DBusValue::String("song".to_string())),
                ]),
            ])))
        }

        async fn list_names(&self, bus: BusType) -> Result<Vec<Destination>, DbusConnectionError> {
            Err(DbusConnectionError::NotInitialized(bus))
        }

        async fn subscribe_name_changes(
            &self,
            bus: BusType,
        ) -> Result<NameChangedStream, DbusConnectionError> {
            Err(DbusConnectionError::NotInitialized(bus))
        }

        async fn subscribe_signal(
            &self,
            sub: DBusSubscription,
        ) -> Result<SignalStream, DbusConnectionError> {
            self.signals.lock().unwrap().push(sub);
            Ok(Box::pin(futures::stream::iter([
                (
                    Path::new("/org/probe"),
                    Member::new("Pinged"),
                    DBusValue::Int(1),
                ),
                (
                    Path::new("/org/probe"),
                    Member::new("Pinged"),
                    DBusValue::Int(2),
                ),
            ])))
        }
    }

    fn subscription(member: &str, path: Option<&str>) -> DBusSubscription {
        DBusSubscription::new(BusType::Session)
            .with_destination(Some(Destination::new("org.probe")))
            .with_path(path.map(Path::new))
            .with_member(Some(Member::new(member)))
    }

    /// A `DBus` state channel whose state already holds `keep`, which every update must carry
    /// over.
    fn channel_with_a_kept_property() -> (watch::Sender<DBusState>, watch::Receiver<DBusState>) {
        let kept = HashMap::from([("keep".to_string(), DBusValue::Bool(true))]);
        watch::channel(DBusState::new(kept))
    }

    /// Waits up to five seconds for the channel's `DBus` properties to equal `expected`.
    async fn reaches(rx: &mut watch::Receiver<DBusState>, expected: &[(&str, DBusValue)]) -> bool {
        let expected: HashMap<String, DBusValue> = expected
            .iter()
            .map(|(key, value)| ((*key).to_string(), value.clone()))
            .collect();
        let wait = until_properties_equal(rx, &expected);
        tokio::time::timeout(std::time::Duration::from_secs(5), wait)
            .await
            .is_ok()
    }

    /// Waits, without a limit, until the channel's `DBus` properties equal `expected`.
    async fn until_properties_equal(
        rx: &mut watch::Receiver<DBusState>,
        expected: &HashMap<String, DBusValue>,
    ) {
        while rx.borrow_and_update().properties() != expected {
            rx.changed().await.unwrap();
        }
    }

    #[test]
    fn properties_changed_merges_each_change_under_its_interface() {
        cranky_test_utils::block_on(async {
            let (dbus_tx, mut rx) = channel_with_a_kept_property();
            let bus = Arc::new(ReplayBus::default());
            let manager = DbusSubscriptionManager::new(bus.clone(), dbus_tx);

            let sub = subscription("PropertiesChanged", Some("/org/probe"));
            manager.subscribe(sub).await.unwrap();

            let expected = [
                ("keep", DBusValue::Bool(true)),
                ("org.Player.Volume", DBusValue::Int(4)),
                ("org.Player.Title", DBusValue::String("song".to_string())),
            ];
            assert!(reaches(&mut rx, &expected).await);
            let object = BusObject::new(
                BusType::Session,
                Destination::new("org.probe"),
                Path::new("/org/probe"),
            );
            assert_eq!(*bus.watched.lock().unwrap(), [object]);
            assert!(bus.signals.lock().unwrap().is_empty());
        });
    }

    #[test]
    fn a_generic_signal_is_stored_under_its_path_and_member() {
        cranky_test_utils::block_on(async {
            let (dbus_tx, mut rx) = channel_with_a_kept_property();
            let bus = Arc::new(ReplayBus::default());
            let manager = DbusSubscriptionManager::new(bus.clone(), dbus_tx);

            let sub = subscription("Pinged", Some("/org/probe"));
            manager.subscribe(sub.clone()).await.unwrap();

            let expected = [
                ("keep", DBusValue::Bool(true)),
                ("/org/probe.Pinged", DBusValue::Int(2)),
            ];
            assert!(reaches(&mut rx, &expected).await);
            assert_eq!(*bus.signals.lock().unwrap(), [sub]);
            assert!(bus.watched.lock().unwrap().is_empty());
        });
    }

    #[test]
    fn properties_changed_without_a_path_is_subscribed_as_a_generic_signal() {
        cranky_test_utils::block_on(async {
            let (dbus_tx, _rx) = channel_with_a_kept_property();
            let bus = Arc::new(ReplayBus::default());
            let manager = DbusSubscriptionManager::new(bus.clone(), dbus_tx);

            let sub = subscription("PropertiesChanged", None);
            manager.subscribe(sub.clone()).await.unwrap();

            assert_eq!(*bus.signals.lock().unwrap(), [sub]);
            assert!(bus.watched.lock().unwrap().is_empty());
        });
    }

    #[test]
    fn a_subscription_the_bus_refuses_returns_its_error() {
        cranky_test_utils::block_on(async {
            let (dbus_tx, _rx) = watch::channel(DBusState::default());
            let manager = DbusSubscriptionManager::new(Arc::new(DisconnectedBus), dbus_tx);

            let properties = manager
                .subscribe(subscription("PropertiesChanged", Some("/org/probe")))
                .await;
            let generic = manager.subscribe(subscription("Pinged", None)).await;

            assert!(matches!(
                properties,
                Err(DbusConnectionError::NotInitialized(BusType::Session))
            ));
            assert!(matches!(
                generic,
                Err(DbusConnectionError::SubscriptionFailed(_))
            ));
        });
    }
}
