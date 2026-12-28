//! The open notifications of the session: one list, held in memory.
//!
//! The store never reads a clock and never calls out: each call is given the time it needs and
//! returns the notifications it closed, for the service to tell their senders.
mod entry;
mod matching;
#[cfg(test)]
mod tests;

use super::close::{Close, CloseReason};
use super::incoming::{Incoming, Residency};
use super::moment::Moment;
use cranky_events::state::notifications::{
    DoNotDisturb, NotificationRequest, NotificationsState, Service, Toast, Urgency,
};
use entry::{Entry, Rules, Seen};
use matching::Match;
use std::fmt;
use std::time::{Duration, Instant};

/// The most open notifications.
const MAX_ENTRIES: usize = 50;

/// What [`Store::notify`] did: the number the sender gets and what was closed to do it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notified {
    id: u32,
    closes: Vec<Close>,
}

impl Notified {
    /// The number of the entry the notification is in.
    #[must_use]
    pub const fn id(&self) -> u32 {
        self.id
    }

    /// The notifications closed to take it in.
    #[must_use]
    pub fn closes(&self) -> &[Close] {
        &self.closes
    }
}

/// What [`Store::invoke`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invoked {
    /// No open entry has the number, or the one that has it offers no action of that key.
    Unknown,
    /// The action ran, closing the entry unless it is resident.
    Ran(Option<Close>),
}

/// The open notifications, at most 50, and whether do not disturb is on.
pub struct Store {
    /// Oldest first, by first arrival.
    entries: Vec<Entry>,
    next_id: u32,
    rules: Rules,
}

impl Store {
    /// An empty store with do not disturb off, showing a toast for `default_timeout` when its
    /// app does not say.
    #[must_use]
    pub const fn new(default_timeout: Duration) -> Self {
        Self {
            entries: Vec::new(),
            next_id: 1,
            rules: Rules::new(default_timeout),
        }
    }

    /// Makes `timeout` the default of the notifications that arrive, replace or repeat from now.
    pub const fn set_default_timeout(&mut self, timeout: Duration) {
        self.rules.set_default_timeout(timeout);
    }

    /// Takes `incoming` in at `moment`: into the entry it replaces or repeats, else as a new one.
    pub fn notify(&mut self, incoming: Incoming, moment: Moment) -> Notified {
        let arrival = (moment, self.rules);
        match matching::find(&self.entries, &incoming) {
            Match::Replace(id) => {
                let closes = self.close_other_tagged(id, &incoming);
                self.update(id, |entry| entry.replace(incoming, arrival));
                Notified { id, closes }
            }
            Match::Repeat(id) => {
                self.update(id, |entry| entry.repeat(incoming, arrival));
                Notified {
                    id,
                    closes: Vec::new(),
                }
            }
            Match::New => self.insert(incoming, moment),
        }
    }

    /// Closes the entry `id` for `reason`; `None` when it is not open.
    pub fn close(&mut self, id: u32, reason: CloseReason) -> Option<Close> {
        let index = self.entries.iter().position(|entry| entry.id() == id)?;
        self.entries.remove(index);
        Some(Close::new(id, reason))
    }

    /// Whether an entry with the number `id` is open.
    #[must_use]
    pub fn holds(&self, id: u32) -> bool {
        self.entries.iter().any(|entry| entry.id() == id)
    }

    /// Runs the action `key` of the entry `id`, which closes it as dismissed unless its app
    /// marked it resident.
    pub fn invoke(&mut self, id: u32, key: &str) -> Invoked {
        let offering = self.entries.iter().find(|entry| entry.id() == id);
        let Some(entry) = offering.filter(|entry| entry.content().offers(key)) else {
            return Invoked::Unknown;
        };
        let close = match entry.content().residency() {
            Residency::Resident => None,
            Residency::Passing => self.close(id, CloseReason::Dismissed),
        };
        Invoked::Ran(close)
    }

    /// Closes every entry for `reason`.
    pub fn close_all(&mut self, reason: CloseReason) -> Vec<Close> {
        self.entries
            .drain(..)
            .map(|entry| Close::new(entry.id(), reason))
            .collect()
    }

    /// The entry a dismissal with no id means: the newest showing as a toast, else the newest.
    #[must_use]
    pub fn newest(&self) -> Option<u32> {
        let mut newest_first = self.entries.iter().rev();
        let shown = newest_first.find(|entry| entry.toast() == Toast::Shown);
        shown.or_else(|| self.entries.last()).map(Entry::id)
    }

    /// Whether toasts are held back.
    #[must_use]
    pub const fn dnd(&self) -> DoNotDisturb {
        self.rules.dnd()
    }

    /// Does what `request` asks, and returns what it closed.
    pub fn apply(&mut self, request: NotificationRequest) -> Vec<Close> {
        match request {
            NotificationRequest::Dismiss(id) => {
                return self.close(id, CloseReason::Dismissed).into_iter().collect();
            }
            NotificationRequest::Clear => return self.close_all(CloseReason::Dismissed),
            NotificationRequest::SetDnd(dnd) => self.set_dnd(dnd),
            NotificationRequest::ToggleDnd => {
                let active = self.rules.dnd() == DoNotDisturb::Active;
                self.set_dnd(DoNotDisturb::from(!active));
            }
            NotificationRequest::MarkRead => self.entries.iter_mut().for_each(Entry::mark_read),
            NotificationRequest::Invoke(invocation) => {
                return match self.invoke(invocation.id(), invocation.key()) {
                    Invoked::Ran(close) => close.into_iter().collect(),
                    Invoked::Unknown => Vec::new(),
                };
            }
        }
        Vec::new()
    }

    /// The earliest instant at which [`Store::expire`] would change something.
    #[must_use]
    pub fn next_deadline(&self) -> Option<Instant> {
        self.entries.iter().filter_map(Entry::deadline).min()
    }

    /// Hides every toast whose time is up at `now`, and closes the transient ones among them.
    pub fn expire(&mut self, now: Instant) -> Vec<Close> {
        self.entries
            .extract_if(.., |entry| entry.run_out(now))
            .map(|entry| Close::new(entry.id(), CloseReason::Expired))
            .collect()
    }

    /// What is published: the entries newest first by first arrival, of a service that is
    /// `available`.
    #[must_use]
    pub fn state(&self, available: Service) -> NotificationsState {
        let items = self.entries.iter().rev().map(Entry::item).collect();
        let unread = self
            .entries
            .iter()
            .filter(|entry| entry.seen() == Seen::Unread);
        let urgent = unread
            .clone()
            .filter(|entry| entry.content().urgency() == Urgency::Critical);
        NotificationsState::new(available, items)
            .with_dnd(self.rules.dnd())
            .with_unread(u32::try_from(unread.count()).unwrap_or(u32::MAX))
            .with_urgent(u32::try_from(urgent.count()).unwrap_or(u32::MAX))
    }

    fn set_dnd(&mut self, dnd: DoNotDisturb) {
        self.rules.set_dnd(dnd);
        if dnd == DoNotDisturb::Active {
            self.entries.iter_mut().for_each(Entry::hold_back);
        }
    }

    fn update(&mut self, id: u32, change: impl FnOnce(&mut Entry)) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id() == id) {
            change(entry);
        }
    }

    /// Closes the entries that share the tag of `incoming` but are not `id`, so an app never has
    /// two open entries with one tag.
    fn close_other_tagged(&mut self, id: u32, incoming: &Incoming) -> Vec<Close> {
        self.entries
            .extract_if(.., |entry| {
                entry.id() != id && entry.content().shares_tag(incoming)
            })
            .map(|entry| Close::new(entry.id(), CloseReason::Expired))
            .collect()
    }

    fn insert(&mut self, incoming: Incoming, moment: Moment) -> Notified {
        let closes = self.make_room().into_iter().collect();
        let id = match incoming.replaces_id() {
            0 => self.free_id(),
            asked => asked,
        };
        let entry = Entry::arrived(id, incoming, (moment, self.rules));
        self.entries.push(entry);
        Notified { id, closes }
    }

    /// Drops the oldest non-critical entry of a full list, else the oldest one.
    fn make_room(&mut self) -> Option<Close> {
        if self.entries.len() < MAX_ENTRIES {
            return None;
        }
        let dropped = self
            .entries
            .iter()
            .find(|entry| entry.content().urgency() != Urgency::Critical)
            .or_else(|| self.entries.first())?
            .id();
        self.close(dropped, CloseReason::Expired)
    }

    fn is_open(&self, id: u32) -> bool {
        self.entries.iter().any(|entry| entry.id() == id)
    }

    /// The next id that no open entry has; never 0.
    fn free_id(&mut self) -> u32 {
        let mut id = self.next_id;
        while self.is_open(id) {
            id = following(id);
        }
        self.next_id = following(id);
        id
    }
}

/// The id after `id`, going round past 0.
fn following(id: u32) -> u32 {
    id.checked_add(1).unwrap_or(1)
}

impl fmt::Debug for Store {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Store")
            .field("entries", &self.entries)
            .field("next_id", &self.next_id)
            .field("rules", &self.rules)
            .finish_non_exhaustive()
    }
}
