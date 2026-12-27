//! The behaviour of the store, and the helpers its tests share.
mod arrival;
mod closing;
mod invoke;
mod limit;
mod replace;
mod threads;
mod toast;

use super::*;
use crate::domain::incoming::Lifetime;
use cranky_events::state::notifications::{NotificationItem, Toast};

/// The default timeout of the stores under test.
const DEFAULT: Duration = Duration::from_secs(5);

/// A store and the instant its test started at.
struct Bench {
    store: Store,
    start: Instant,
}

impl Bench {
    fn new() -> Self {
        Self {
            store: Store::new(DEFAULT),
            start: Instant::now(),
        }
    }

    /// `seconds` after the start, on both clocks.
    fn moment(&self, seconds: u64) -> Moment {
        Moment::new(i64::try_from(seconds).unwrap(), self.after(seconds))
    }

    fn after(&self, seconds: u64) -> Instant {
        self.start
            .checked_add(Duration::from_secs(seconds))
            .unwrap()
    }

    fn send(&mut self, incoming: Incoming) -> u32 {
        self.send_at(incoming, 0).id()
    }

    fn send_at(&mut self, incoming: Incoming, seconds: u64) -> Notified {
        let moment = self.moment(seconds);
        self.store.notify(incoming, moment)
    }

    fn expire(&mut self, seconds: u64) -> Vec<Close> {
        let now = self.after(seconds);
        self.store.expire(now)
    }

    fn state(&self) -> NotificationsState {
        self.store.state(Service::Available)
    }

    fn ids(&self) -> Vec<u32> {
        self.state()
            .items()
            .iter()
            .map(NotificationItem::id)
            .collect()
    }

    fn item(&self, id: u32) -> NotificationItem {
        self.state()
            .items()
            .iter()
            .find(|item| item.id() == id)
            .cloned()
            .expect("an open entry")
    }

    fn toast(&self, id: u32) -> Toast {
        self.item(id).toast()
    }

    /// How long after the start the next deadline is.
    fn deadline(&self) -> Option<Duration> {
        self.store
            .next_deadline()
            .map(|deadline| deadline.duration_since(self.start))
    }
}

/// A notification of the app `mail` saying `summary`.
fn note(summary: &str) -> Incoming {
    Incoming::new(("mail", summary, "body"))
}

fn critical(summary: &str) -> Incoming {
    note(summary).with_urgency(Urgency::Critical)
}

fn transient(summary: &str) -> Incoming {
    note(summary).with_lifetime(Lifetime::Transient)
}

fn tagged(summary: &str, tag: &str) -> Incoming {
    note(summary).with_tag(tag.to_owned())
}

fn expired(id: u32) -> Close {
    Close::new(id, CloseReason::Expired)
}

fn dismissed(id: u32) -> Close {
    Close::new(id, CloseReason::Dismissed)
}
