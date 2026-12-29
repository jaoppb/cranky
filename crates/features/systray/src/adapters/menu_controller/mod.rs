//! Which menu is open, one in the whole tray, and the only way it is published.
use cranky_events::signals::SignalHub;
use cranky_events::state::systray::{MenuRequest, SystrayId, SystrayMenu};
use cranky_primitives::MonitorId;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::mpsc;

/// The item a menu belongs to and the output it was opened on.
pub(super) type MenuOwner = (SystrayId, MonitorId);

#[derive(Debug)]
struct Current {
    owner: MenuOwner,
    requests: mpsc::UnboundedSender<MenuRequest>,
}

#[derive(Debug, Default)]
struct Slot {
    generation: u64,
    current: Option<Current>,
}

impl Slot {
    /// Forgets the menu; whoever holds the old generation can publish no more.
    fn clear(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.current = None;
    }
}

/// One opening of a menu, from the click until something closes it.
#[derive(Debug)]
pub(super) struct Session {
    pub(super) generation: u64,
    pub(super) owner: MenuOwner,
    /// The requests for this menu; ends when the menu is closed or replaced.
    pub(super) requests: mpsc::UnboundedReceiver<MenuRequest>,
}

/// Shared by every clone: the tray's one open menu.
#[derive(Debug, Clone)]
pub(super) struct MenuController {
    hub: Arc<SignalHub>,
    slot: Arc<Mutex<Slot>>,
}

impl MenuController {
    pub(super) fn new(hub: Arc<SignalHub>) -> Self {
        Self {
            hub,
            slot: Arc::default(),
        }
    }

    fn slot(&self) -> MutexGuard<'_, Slot> {
        // A poisoned lock still holds a whole value: nothing is left half written.
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Publishes `menu`, waking subscribers only when it differs from what is published.
    fn show(&self, menu: Option<SystrayMenu>) {
        self.hub.systray_menu_tx().send_if_modified(|published| {
            let changed = *published != menu;
            *published = menu;
            changed
        });
    }

    /// Closes what is open. Opens a session for `owner`, unless its menu was the open one.
    pub(super) fn toggle(&self, owner: MenuOwner) -> Option<Session> {
        let mut slot = self.slot();
        let was_open = slot
            .current
            .as_ref()
            .is_some_and(|open| open.owner == owner);
        slot.clear();
        self.show(None);
        if was_open {
            return None;
        }
        let (sender, requests) = mpsc::unbounded_channel();
        slot.current = Some(Current {
            owner: owner.clone(),
            requests: sender,
        });
        Some(Session {
            generation: slot.generation,
            owner,
            requests,
        })
    }

    /// Publishes `menu` when its session is still the current one.
    pub(super) fn publish(&self, generation: u64, menu: SystrayMenu) {
        let slot = self.slot();
        if slot.generation == generation {
            self.show(Some(menu));
        }
    }

    /// Closes the menu of `generation`; `false` when it was already closed or replaced.
    pub(super) fn end(&self, generation: u64) -> bool {
        let mut slot = self.slot();
        let current = slot.generation == generation;
        if current {
            slot.clear();
            self.show(None);
        }
        // Held until here so no other session publishes between the two.
        drop(slot);
        current
    }

    pub(super) fn close(&self) {
        let mut slot = self.slot();
        slot.clear();
        self.show(None);
        drop(slot);
    }

    /// Closes the menu, or hands `request` to the session of the open one.
    pub(super) fn request(&self, request: MenuRequest) {
        if request == MenuRequest::Close {
            self.close();
            return;
        }
        match self.slot().current.as_ref() {
            // A session that already ended takes its receiver with it.
            Some(current) => drop(current.requests.send(request)),
            None => log_no_menu(request),
        }
    }
}

/// Logs a request made with no menu open, out of line to keep its caller under `cognitive_complexity`.
fn log_no_menu(request: MenuRequest) {
    tracing::debug!("Ignored {request:?}: no tray menu is open");
}

#[cfg(test)]
mod tests;
