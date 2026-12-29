//! The notification service against the private bus: the zbus adapter run in the case's own
//! process, and the real binary that starts it from its configuration.

pub mod client;
pub mod command_line;
pub mod notify_bar;
pub mod notify_calls;
pub mod notify_names;
pub mod remembered;

use crate::cases::Case;
use crate::support::{Context, Outcome, within};
use client::Client;
use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use cranky_events::state::notifications::{NotificationsState, Service};
use cranky_images::domain::shelf::PictureShelf;
use cranky_notifications::adapters::{
    NotificationService, NotificationThread, ZbusNotificationBus,
};
use cranky_store::adapters::MemoryStore;
use std::sync::Arc;

pub(crate) fn cases() -> Vec<Case> {
    let mut cases = notify_calls::cases();
    cases.extend(notify_names::cases());
    cases.extend(notify_bar::cases());
    cases.extend(command_line::cases());
    cases.extend(remembered::cases());
    cases
}

/// A service on the case's session bus, with a hub of its own and an app that talks to it.
pub(crate) struct Served {
    pub(crate) hub: Arc<SignalHub>,
    pub(crate) client: Client,
    pub(crate) shelf: PictureShelf,
    _thread: NotificationThread,
}

impl Served {
    /// Starts the service without waiting for it to have the name.
    pub(crate) async fn start() -> Outcome<Self> {
        let client = Client::connect().await?;
        let hub = Arc::new(SignalHub::new(Config::default()));
        let shelf = PictureShelf::default();
        let bus = ZbusNotificationBus::new(shelf.clone());
        let service = NotificationService::new(Box::new(bus), &hub, &MemoryStore::default());
        let thread = NotificationThread::spawn(service).context("start the service")?;
        Ok(Self {
            hub,
            client,
            shelf,
            _thread: thread,
        })
    }

    /// Starts the service and waits for it to have the name.
    pub(crate) async fn owning() -> Outcome<Self> {
        let served = Self::start().await?;
        served.until("the name to be Cranky's", available).await?;
        Ok(served)
    }

    /// The published state once it is as `wanted`.
    pub(crate) async fn until(
        &self,
        what: &str,
        wanted: impl FnMut(&NotificationsState) -> bool,
    ) -> Outcome<NotificationsState> {
        let mut states = self.hub.notifications_rx();
        let found = within(what, states.wait_for(wanted)).await?;
        Ok(found.context("the hub is gone")?.clone())
    }
}

pub(crate) fn available(state: &NotificationsState) -> bool {
    state.available() == Service::Available
}
