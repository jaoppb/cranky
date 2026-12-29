//! The notification service: one loop that owns the store, fed by the session bus, the requests
//! of the modules, its own timers and the configuration.
mod dnd;
mod link;
mod orders;
mod outbox;
mod publisher;

use std::convert::Infallible;
use std::pin::pin;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::sync::watch;
use tokio::time::Instant;

use cranky_config::domain::Config;
use cranky_events::signals::{RequestLender, RequestLoan, SignalHub};
use cranky_events::state::notification_command::NotificationOrder;
use cranky_events::state::notifications::{Invocation, NotificationRequest, Service};
use cranky_store::ports::Store as SavedData;

use crate::domain::close::{Close, CloseReason};
use crate::domain::moment::Moment;
use crate::domain::store::{Invoked, Store};
use crate::ports::{Arrival, BusEvent, CloseAnswer, CloseAsked, NotificationBus, Owner, Ownership};
use dnd::SavedDnd;
use link::{Link, News};
use outbox::{Notice, Outbox};
use publisher::Publisher;

/// How long the goodbye on the bus may take when the service stops.
const GOODBYE: Duration = Duration::from_millis(200);

/// Receives the notifications of the session and keeps the hub's list of them current.
pub struct NotificationService {
    bus: Arc<dyn NotificationBus>,
    store: Store,
    saved: SavedDnd,
    publisher: Publisher,
    config_rx: watch::Receiver<Config>,
    lender: RequestLender<NotificationRequest>,
    orders: RequestLender<NotificationOrder>,
}

impl std::fmt::Debug for NotificationService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NotificationService")
            .field("store", &self.store)
            .field("publisher", &self.publisher)
            .finish_non_exhaustive()
    }
}

impl NotificationService {
    /// A service that receives from `bus` and publishes to `hub`, with do not disturb as `data`
    /// has it saved; every change of it is saved there.
    #[must_use]
    pub fn new(bus: Box<dyn NotificationBus>, hub: &SignalHub, data: &dyn SavedData) -> Self {
        let mut config_rx = hub.config_rx();
        let mut store = Store::new(configured_timeout(&mut config_rx));
        let mut saved = SavedDnd::open(data);
        store.apply(NotificationRequest::SetDnd(saved.read()));
        Self {
            bus: Arc::from(bus),
            store,
            saved,
            publisher: Publisher::new(hub.notifications_tx()),
            config_rx,
            lender: hub.notification_requests(),
            orders: hub.notification_orders(),
        }
    }

    /// Serves notifications until `stop` resolves, reconnecting whenever the bus goes; then it
    /// closes every notification, gives the name up and publishes that it is unavailable.
    pub async fn run(self, stop: impl Future<Output = ()>) {
        let mut running = Running {
            requests: self.lender.borrow().await,
            orders: self.orders.borrow().await,
            link: Link::new(self.bus),
            store: self.store,
            saved: self.saved,
            publisher: self.publisher,
            config_rx: self.config_rx,
            name: None,
            outbox: Outbox::default(),
        };
        let stop = pin!(stop);
        tokio::select! {
            biased;
            () = stop => {}
            never = running.serve() => match never {},
        }
        running.say_goodbye().await;
        drop(running);
    }
}

/// What ended a wait.
enum Wake {
    Bus(News),
    Request(NotificationRequest),
    Order(NotificationOrder),
    Config,
    Cleared,
    Deadline,
    Publish,
}

/// The service while it runs.
struct Running {
    requests: RequestLoan<NotificationRequest>,
    orders: RequestLoan<NotificationOrder>,
    link: Link,
    store: Store,
    saved: SavedDnd,
    publisher: Publisher,
    config_rx: watch::Receiver<Config>,
    /// Who has the name, `None` while there is no session or it has not said.
    name: Option<Ownership>,
    outbox: Outbox,
}

impl Running {
    async fn serve(&mut self) -> Infallible {
        loop {
            let wake = self.wait().await;
            self.take_up_a_clear();
            self.handle(wake);
            self.saved.save(self.store.dnd());
            self.outbox.send(&mut self.link).await;
            let available = self.available();
            let store = &self.store;
            self.publisher.offer(|| store.state(available));
        }
    }

    async fn wait(&mut self) -> Wake {
        let deadline = self.store.next_deadline().map(Instant::from_std);
        let publish = self.publisher.due();
        tokio::select! {
            news = self.link.next() => Wake::Bus(news),
            wake = asked(&mut self.requests, &mut self.config_rx) => wake,
            Some(order) = self.orders.recv() => Wake::Order(order),
            () = self.saved.cleared() => Wake::Cleared,
            wake = timer(deadline, publish) => wake,
        }
    }

    fn handle(&mut self, wake: Wake) {
        match wake {
            Wake::Bus(news) => self.heard(news),
            Wake::Request(request) => self.requested(request),
            Wake::Order(order) => self.ordered(order),
            Wake::Config => {
                let timeout = configured_timeout(&mut self.config_rx);
                self.store.set_default_timeout(timeout);
            }
            Wake::Deadline => {
                let closes = self.store.expire(Instant::now().into_std());
                self.queue(closes);
            }
            Wake::Cleared => self.read_again(),
            Wake::Publish => {}
        }
    }

    fn requested(&mut self, request: NotificationRequest) {
        log_request(&request);
        match request {
            NotificationRequest::Invoke(invocation) => {
                let _ = self.invoke(invocation);
            }
            other => {
                let closes = self.store.apply(other);
                self.queue(closes);
            }
        }
    }

    /// Runs an action, which only the holder of the name can tell the app of; `None` when
    /// nothing ran.
    fn invoke(&mut self, invocation: Invocation) -> Option<()> {
        if self.available() == Service::Unavailable {
            log_not_ours(invocation.id());
            return None;
        }
        match self.store.invoke(invocation.id(), invocation.key()) {
            Invoked::Unknown => {
                log_no_action(invocation.id());
                None
            }
            Invoked::Ran(close) => {
                self.outbox.push(Notice::Invoked(invocation));
                self.queue(close.into_iter().collect());
                Some(())
            }
        }
    }

    fn heard(&mut self, news: News) {
        match news {
            News::Opened(session) => self.link.opened(session),
            News::Failed(error) => {
                self.name = None;
                self.outbox.clear();
                self.link.failed(&error);
            }
            News::Event(BusEvent::Arrived(arrival)) => self.arrived(arrival),
            News::Event(BusEvent::CloseAsked(asked)) => self.close_asked(asked),
            News::Event(BusEvent::Name(ownership)) => self.named(ownership),
        }
    }

    fn arrived(&mut self, arrival: Arrival) {
        let (incoming, answer) = arrival.into_parts();
        log_arrival(&incoming);
        let notified = self.store.notify(incoming, now());
        let _ = answer.send(notified.id());
        log_taken(notified.id());
        self.queue(notified.closes().to_vec());
    }

    fn close_asked(&mut self, asked: CloseAsked) {
        let (id, answer) = asked.into_parts();
        let close = self.store.close(id, CloseReason::Closed);
        let found = close.map_or(CloseAnswer::NotFound, |_| CloseAnswer::Found);
        let _ = answer.send(found);
        self.queue(close.into_iter().collect());
    }

    fn named(&mut self, ownership: Ownership) {
        if self.name.as_ref() == Some(&ownership) {
            return;
        }
        log_name(&ownership);
        if ownership != Ownership::Ours {
            self.outbox.clear();
        }
        self.name = Some(ownership);
    }

    fn available(&self) -> Service {
        Service::from(self.name == Some(Ownership::Ours))
    }

    /// Keeps `closes` for the bus; without the name they are never sent.
    fn queue(&mut self, closes: Vec<Close>) {
        closes.iter().copied().for_each(log_close);
        if self.available() == Service::Available {
            self.outbox.extend(closes.into_iter().map(Notice::Closed));
        }
    }

    async fn say_goodbye(&mut self) {
        let closes = self.store.close_all(CloseReason::Expired);
        self.queue(closes);
        let leaving = async {
            self.outbox.send(&mut self.link).await;
            self.link.release().await;
        };
        if tokio::time::timeout(GOODBYE, leaving).await.is_err() {
            log_goodbye_cut();
        }
        self.publisher
            .publish(self.store.state(Service::Unavailable));
    }
}

/// Waits for a request of a module or for a change of the configuration.
async fn asked(
    requests: &mut RequestLoan<NotificationRequest>,
    config_rx: &mut watch::Receiver<Config>,
) -> Wake {
    tokio::select! {
        Some(request) = requests.recv() => Wake::Request(request),
        Ok(()) = config_rx.changed() => Wake::Config,
        else => std::future::pending().await,
    }
}

/// Waits for the next toast to run out or for a held change to be due; for ever with neither.
async fn timer(deadline: Option<Instant>, publish: Option<Instant>) -> Wake {
    tokio::select! {
        () = reached(deadline) => Wake::Deadline,
        () = reached(publish) => Wake::Publish,
    }
}

/// Waits until `instant`, for ever when there is none.
async fn reached(instant: Option<Instant>) {
    match instant {
        Some(instant) => tokio::time::sleep_until(instant).await,
        None => std::future::pending().await,
    }
}

/// The toast time of the configuration, which is now seen.
fn configured_timeout(config_rx: &mut watch::Receiver<Config>) -> Duration {
    let millis = config_rx
        .borrow_and_update()
        .notifications()
        .timeout_ms()
        .millis();
    Duration::from_millis(millis)
}

/// Now, on both clocks; the Unix epoch when the wall clock is before it.
fn now() -> Moment {
    let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH).ok();
    let seconds = since_epoch.and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok());
    Moment::new(seconds.unwrap_or(0), Instant::now().into_std())
}

/// Logs a notification as it arrives, which prints none of its text.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_arrival(incoming: &crate::domain::incoming::Incoming) {
    tracing::trace!("Received {incoming:?}");
}

/// Logs the number an arrival was given.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_taken(id: u32) {
    tracing::debug!("Notification {id} arrived");
}

/// Logs that a notification left the list.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_close(close: Close) {
    tracing::debug!("Notification {} closed: {:?}", close.id(), close.reason());
}

/// Logs a request of a module.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_request(request: &NotificationRequest) {
    tracing::debug!("Asked to {request:?}");
}

/// Logs that an action was dropped because Cranky does not have the name.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_not_ours(id: u32) {
    tracing::debug!("The action of notification {id} was dropped: the name is not Cranky's");
}

/// Logs that an action was asked of an entry that does not offer it.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_no_action(id: u32) {
    tracing::debug!("Notification {id} offers no such action");
}

/// Logs who has the notification name now.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_name(ownership: &Ownership) {
    match ownership {
        Ownership::Ours => log_ours(),
        Ownership::HeldBy(owner) => log_held(owner),
    }
}

/// Logs that Cranky has the notification name.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_ours() {
    tracing::info!("Receiving the notifications of the session");
}

/// Logs who has the notification name instead of Cranky.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_held(owner: &Owner) {
    tracing::warn!("Notifications are unavailable: {owner} receives them");
}

/// Logs that the bus did not take the goodbye in time.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_goodbye_cut() {
    tracing::debug!("The bus did not answer the goodbye of the notification service in time");
}

#[cfg(test)]
mod tests;
