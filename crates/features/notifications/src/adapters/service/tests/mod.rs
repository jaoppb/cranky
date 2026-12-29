//! The service against the fake bus, and the helpers its tests share.
mod arrival;
mod invoke;
mod logs;
mod name;
mod orders;
mod outage;
mod publishing;
mod remembered;
mod stop;
mod threads;

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use cranky_events::state::notifications::{
    DoNotDisturb, NotificationItem, NotificationRequest, NotificationsState, Service, Toast,
};
use cranky_store::adapters::MemoryStore;

use super::NotificationService;
use super::publisher::WINDOW;
use crate::domain::incoming::{Incoming, Lifetime};
use crate::ports::{CloseAnswer, Owner, Ownership};
use crate::test_support::{Answering, FakeBus, FakeSessionHandle};
use cranky_events::state::notifications::Urgency;

/// Longer than anything here takes.
const PATIENCE: Duration = Duration::from_secs(10);

/// A configuration with the table `[notifications]` holding `table`.
fn config(table: &str) -> Config {
    Config::default().with_notifications(toml::from_str(table).unwrap())
}

/// A notification of the app `mail` saying `summary`.
fn note(summary: &str) -> Incoming {
    Incoming::new(("mail", summary, "body"))
}

/// A service running on the test's runtime, with its first session.
struct Started {
    hub: Arc<SignalHub>,
    bus: FakeBus,
    saved: Arc<MemoryStore>,
    session: FakeSessionHandle,
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

/// A service on `hub` whose first connection opens a session.
fn start_on(hub: Arc<SignalHub>) -> Started {
    start_keeping(hub, Arc::new(MemoryStore::default()))
}

/// A service on `hub` that keeps its data in `saved`.
fn start_keeping(hub: Arc<SignalHub>, saved: Arc<MemoryStore>) -> Started {
    let bus = FakeBus::default();
    let session = bus.accept();
    let service = NotificationService::new(Box::new(bus.clone()), &hub, saved.as_ref());
    let (stop, stopped) = oneshot::channel();
    let task = tokio::spawn(service.run(async move {
        let _ = stopped.await;
    }));
    Started {
        hub,
        bus,
        saved,
        session,
        stop,
        task,
    }
}

fn start(config: Config) -> Started {
    start_on(Arc::new(SignalHub::new(config)))
}

/// A started service that has the name.
async fn owning(config: Config) -> Started {
    let started = start(config);
    started.session.name(Ownership::Ours);
    started.until(available).await;
    started
}

fn available(state: &NotificationsState) -> bool {
    state.available() == Service::Available
}

fn unavailable(state: &NotificationsState) -> bool {
    !available(state)
}

/// The state of `hub` once it is as `wanted`.
async fn state_of(
    hub: &SignalHub,
    wanted: impl FnMut(&NotificationsState) -> bool,
) -> NotificationsState {
    let mut states = hub.notifications_rx();
    let found = tokio::time::timeout(PATIENCE, states.wait_for(wanted)).await;
    found.expect("the state in time").expect("a hub").clone()
}

impl Started {
    async fn until(&self, wanted: impl FnMut(&NotificationsState) -> bool) -> NotificationsState {
        state_of(&self.hub, wanted).await
    }

    async fn holding(&self, count: usize) -> NotificationsState {
        self.until(|state| state.items().len() == count).await
    }

    /// Sends `incoming` and returns its number.
    async fn arrive(&self, incoming: Incoming) -> u32 {
        answered(self.session.arrive(incoming)).await
    }

    fn ask(&self, request: NotificationRequest) {
        self.hub.request_notifications(request);
    }

    async fn stop(self) {
        stopped(self.stop, self.task).await;
    }
}

async fn answered<T>(answer: oneshot::Receiver<T>) -> T {
    let answer = tokio::time::timeout(PATIENCE, answer).await;
    answer.expect("an answer in time").expect("an answer")
}

async fn stopped(stop: oneshot::Sender<()>, task: JoinHandle<()>) {
    stop.send(()).unwrap();
    let ended = tokio::time::timeout(PATIENCE, task).await;
    ended.expect("a stop in time").expect("no panic");
}

/// The closes told to `session`, as numbers and the specification's reasons.
fn told(session: &FakeSessionHandle) -> Vec<(u32, u32)> {
    session
        .closes()
        .iter()
        .map(|close| (close.id(), close.reason().number()))
        .collect()
}

fn ids(state: &NotificationsState) -> Vec<u32> {
    state.items().iter().map(NotificationItem::id).collect()
}

fn toast_of(state: &NotificationsState, id: u32) -> Option<Toast> {
    let item = state.items().iter().find(|item| item.id() == id);
    item.map(NotificationItem::toast)
}
