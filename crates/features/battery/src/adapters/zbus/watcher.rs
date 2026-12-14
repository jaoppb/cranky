//! Watches `UPower` on the system bus, keeping the hub's battery state up to date.
use std::pin::Pin;
use std::sync::Arc;

use tokio::sync::watch;
use tokio_stream::{Stream, StreamExt};

use cranky_dbus::domain::{BusType, DBusSubscription, Destination, Interface, Member};
use cranky_dbus::ports::{DbusConnectionError, DbusConnectionPort};
use cranky_events::signals::SignalHub;
use cranky_events::state::battery::BatteryState;

use super::loader::{UPOWER, load};

/// A stream that yields once for each thing that makes the battery state worth reading again.
type Triggers = Pin<Box<dyn Stream<Item = ()> + Send>>;

/// Watches `UPower` and keeps the hub's battery state current.
pub struct ZbusBatteryAdapter {
    conn: Arc<dyn DbusConnectionPort>,
    battery_tx: watch::Sender<BatteryState>,
}

impl std::fmt::Debug for ZbusBatteryAdapter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ZbusBatteryAdapter")
            .field("battery_tx", &self.battery_tx)
            .finish_non_exhaustive()
    }
}

impl ZbusBatteryAdapter {
    /// A watcher on `conn` that publishes to `hub`'s battery channel.
    #[must_use]
    pub fn new(conn: Arc<dyn DbusConnectionPort>, hub: &SignalHub) -> Self {
        Self {
            conn,
            battery_tx: hub.battery_tx(),
        }
    }

    /// Publishes the batteries `UPower` reports now, then republishes them on every change `UPower`
    /// signals, including `UPower` itself appearing on or leaving the bus.
    ///
    /// # Errors
    ///
    /// Returns [`DbusConnectionError`] if the system bus cannot be subscribed to; the battery
    /// state then stays absent.
    pub async fn start_watching(&self) -> Result<(), DbusConnectionError> {
        let triggers = self.triggers().await?;
        publish(&self.battery_tx, load(&self.conn).await);
        tokio::spawn(follow(triggers, self.conn.clone(), self.battery_tx.clone()));
        Ok(())
    }

    /// Subscribes before the first read, so no change slips in between the two.
    async fn triggers(&self) -> Result<Triggers, DbusConnectionError> {
        let names = self.conn.subscribe_name_changes(BusType::System).await?;
        let names = names.filter(|event| event.name().as_str() == UPOWER);
        let properties = self.signals("org.freedesktop.DBus.Properties", Some("PropertiesChanged"));
        let devices = self.signals(UPOWER, None);
        let (properties, devices) = (properties.await?, devices.await?);
        let all = names
            .map(|_| ())
            .merge(properties.map(|_| ()))
            .merge(devices.map(|_| ()));
        Ok(Box::pin(all))
    }

    /// The signals of `interface` (only `member` when given) that `UPower` sends.
    async fn signals(
        &self,
        interface: &str,
        member: Option<&str>,
    ) -> Result<cranky_dbus::domain::SignalStream, DbusConnectionError> {
        let subscription = DBusSubscription::new(BusType::System)
            .with_destination(Some(Destination::new(UPOWER)))
            .with_interface(Some(Interface::new(interface)))
            .with_member(member.map(Member::new));
        self.conn.subscribe_signal(subscription).await
    }
}

/// Reads the battery state again for each of `triggers`, until the stream ends.
async fn follow(
    mut triggers: Triggers,
    conn: Arc<dyn DbusConnectionPort>,
    tx: watch::Sender<BatteryState>,
) {
    while triggers.next().await.is_some() {
        publish(&tx, load(&conn).await);
    }
}

/// Publishes `state`, waking the modules only when it differs from the published one.
fn publish(tx: &watch::Sender<BatteryState>, state: BatteryState) {
    tx.send_if_modified(|current| {
        if *current == state {
            return false;
        }
        *current = state;
        true
    });
}
