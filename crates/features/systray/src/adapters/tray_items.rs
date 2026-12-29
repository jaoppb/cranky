//! The tray's tracked items, shared by every task that follows an item, and the hub their state
//! is published on.
use cranky_events::signals::SignalHub;
use cranky_events::state::systray::{SystrayId, SystrayItem, SystrayState};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use tokio::sync::{RwLock, watch};

/// The registry of tracked items together with the hub that publishes it: whoever changes the
/// items publishes the new state through the same value.
#[derive(Debug, Clone)]
pub(super) struct TrayItems {
    items: Arc<RwLock<BTreeMap<SystrayId, SystrayItem>>>,
    hub: Arc<SignalHub>,
}

impl TrayItems {
    #[must_use]
    pub(super) const fn new(
        items: Arc<RwLock<BTreeMap<SystrayId, SystrayItem>>>,
        hub: Arc<SignalHub>,
    ) -> Self {
        Self { items, hub }
    }

    #[must_use]
    pub(super) const fn items(&self) -> &Arc<RwLock<BTreeMap<SystrayId, SystrayItem>>> {
        &self.items
    }

    /// A receiver of what [`Self::publish`] sends.
    pub(super) fn subscribe(&self) -> watch::Receiver<SystrayState> {
        self.hub.systray_rx()
    }

    /// Sends a snapshot of the tracked items on the hub's systray channel.
    pub(super) async fn publish(&self) {
        let state = {
            let lock = self.items.read().await;
            SystrayState::new(lock.clone())
        };
        let _ = self.hub.systray_tx().send(state);
    }

    /// Stores `item` under `id`, then publishes the new state once the lock is released.
    pub(super) async fn insert_and_publish(&self, id: SystrayId, item: SystrayItem) {
        {
            let mut lock = self.items.write().await;
            lock.insert(id, item);
        }
        self.publish().await;
    }

    /// Drops the item under `id`, then publishes the new state once the lock is released.
    pub(super) async fn remove_and_publish(&self, id: &SystrayId) {
        {
            let mut lock = self.items.write().await;
            lock.remove(id);
        }
        self.publish().await;
    }
}

impl TrayItems {
    /// Drops the items whose id is not in `keep`, then publishes the new state once the lock is
    /// released.
    pub(super) async fn retain_and_publish(&self, keep: &BTreeSet<SystrayId>) {
        {
            let mut lock = self.items.write().await;
            lock.retain(|id, _| keep.contains(id));
        }
        self.publish().await;
    }
}

#[cfg(test)]
mod tests {
    use super::TrayItems;
    use crate::adapters::tests::fixtures::item;
    use cranky_config::domain::Config;
    use cranky_events::signals::SignalHub;
    use cranky_events::state::systray::SystrayId;
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;
    use tokio::sync::RwLock;

    #[test]
    fn test_retain_keeps_listed_items_drops_the_rest_and_publishes() {
        let hub = Arc::new(SignalHub::new(Config::default()));
        let tray = TrayItems::new(Arc::new(RwLock::new(BTreeMap::new())), hub.clone());
        let (kept, dropped) = (SystrayId::new("kept"), SystrayId::new("dropped"));
        cranky_test_utils::block_on(async {
            tray.insert_and_publish(kept.clone(), item("kept", ":1.1"))
                .await;
            tray.insert_and_publish(dropped.clone(), item("dropped", ":1.2"))
                .await;
            tray.retain_and_publish(&BTreeSet::from([kept.clone()]))
                .await;
        });
        let published = hub.systray_rx().borrow().clone();
        let ids: Vec<_> = published.items().keys().cloned().collect();
        assert_eq!(ids, vec![kept]);
    }
}
