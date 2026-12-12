//! Delivers each pointer and lifecycle event to the one module it is for, never dropping a discrete one.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use super::{InteractionEvent, PointerEvent};
use cranky_primitives::{ModuleId, MonitorId};

/// What the router carries: the module it is for, the monitor and the event.
pub type PointerMessage = (ModuleId, MonitorId, InteractionEvent);

/// What a module's inbox yields: the monitor and the event, the module being the inbox's own.
pub type InboxMessage = (MonitorId, InteractionEvent);

/// Routes every [`PointerMessage`] to the inbox its module registered, so a motion burst never
/// wakes an unrelated module and never pushes a discrete event out of a bounded queue.
///
/// The queues are unbounded on purpose: a module whose script hangs lets its own motions pile up
/// until it recovers, which is the price of never dropping a click.
#[derive(Default)]
pub struct PointerRouter {
    routes: Mutex<HashMap<ModuleId, UnboundedSender<InboxMessage>>>,
    taps: Mutex<Vec<UnboundedSender<PointerMessage>>>,
}

impl std::fmt::Debug for PointerRouter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let routes = lock(&self.routes).len();
        formatter
            .debug_struct("PointerRouter")
            .field("routes", &routes)
            .finish_non_exhaustive()
    }
}

/// The guard of `mutex`, even when a holder panicked: a route map stays valid across a panic.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl PointerRouter {
    /// The inbox of `module`; registering again replaces the previous inbox, which then closes.
    pub fn register(&self, module: ModuleId) -> PointerInbox {
        let (sender, receiver) = unbounded_channel();
        lock(&self.routes).insert(module, sender);
        PointerInbox {
            receiver,
            held: None,
        }
    }

    /// Delivers `message` to `module`; dropped when that module has no live inbox.
    pub fn send(&self, module: ModuleId, message: InboxMessage) {
        let (monitor, event) = message;
        lock(&self.taps).retain(|tap| tap.send((module, monitor.clone(), event.clone())).is_ok());
        let mut routes = lock(&self.routes);
        let Some(sender) = routes.get(&module) else {
            return;
        };
        if sender.send((monitor, event)).is_err() {
            routes.remove(&module);
        }
    }
    /// A receiver of every message sent, whether or not its module is registered.
    pub fn tap(&self) -> UnboundedReceiver<PointerMessage> {
        let (sender, receiver) = unbounded_channel();
        lock(&self.taps).push(sender);
        receiver
    }
}

/// The queue of one module: yields its messages in order, folding a run of motions into the last.
#[derive(Debug)]
pub struct PointerInbox {
    receiver: UnboundedReceiver<InboxMessage>,
    held: Option<InboxMessage>,
}

impl PointerInbox {
    /// The next message, or none once the router replaced this inbox or was dropped.
    ///
    /// Cancel-safe: the only await is the first receive, before anything is taken or held.
    pub async fn recv(&mut self) -> Option<InboxMessage> {
        let mut current = match self.held.take() {
            Some(held) => held,
            None => self.receiver.recv().await?,
        };
        while let Some(next) = self.next_in_run(&current) {
            current = next;
        }
        Some(current)
    }

    /// The queued message that supersedes the motion `current`; one that does not is held back.
    fn next_in_run(&mut self, current: &InboxMessage) -> Option<InboxMessage> {
        let next = self.receiver.try_recv().ok()?;
        if continues_motion_run(current, &next) {
            return Some(next);
        }
        self.held = Some(next);
        None
    }
}

/// Whether `current` and `next` are both motions on the same monitor and surface, so `next`
/// makes `current` obsolete.
fn continues_motion_run(current: &InboxMessage, next: &InboxMessage) -> bool {
    let (
        InteractionEvent::Pointer(PointerEvent::PointerMotion { surface, .. }),
        InteractionEvent::Pointer(PointerEvent::PointerMotion {
            surface: next_surface,
            ..
        }),
    ) = (&current.1, &next.1)
    else {
        return false;
    };
    current.0 == next.0 && surface == next_surface
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt;

    use super::{InboxMessage, PointerInbox, PointerRouter};
    use crate::core::{
        InteractionEvent, PointerButton, PointerEvent, SurfaceKind, SurfaceLifecycleEvent,
    };
    use cranky_primitives::geometry::Position;
    use cranky_primitives::{ModuleId, MonitorId};

    const ONE: ModuleId = ModuleId::new(1);
    const TWO: ModuleId = ModuleId::new(2);

    fn message(monitor: &str, event: PointerEvent) -> InboxMessage {
        (MonitorId::new(monitor), InteractionEvent::Pointer(event))
    }

    /// Sends `message` through `router` to `module`.
    fn send(router: &PointerRouter, module: ModuleId, message: InboxMessage) {
        router.send(module, message);
    }

    fn motion(monitor: &str, x: i32) -> InboxMessage {
        let surface = SurfaceKind::Bar;
        message(
            monitor,
            PointerEvent::PointerMotion {
                surface,
                pos: Position::new(x, 0),
            },
        )
    }

    fn click() -> InboxMessage {
        let event = PointerEvent::Click {
            surface: SurfaceKind::Bar,
            button: PointerButton::Left,
            pos: Position::new(0, 0),
        };
        message("DP-1", event)
    }

    fn leave() -> InboxMessage {
        let surface = SurfaceKind::Bar;
        message("DP-1", PointerEvent::PointerLeave { surface })
    }

    fn dismissed() -> InboxMessage {
        let event = InteractionEvent::Lifecycle(SurfaceLifecycleEvent::PopupDismissed);
        (MonitorId::new("DP-1"), event)
    }

    /// Everything `inbox` has queued, as its consumer would see it.
    fn drain(inbox: &mut PointerInbox) -> Vec<InboxMessage> {
        let mut seen = Vec::new();
        while let Some(Some(next)) = inbox.recv().now_or_never() {
            seen.push(next);
        }
        seen
    }

    fn drain_one(inbox: &mut PointerInbox) -> Option<InboxMessage> {
        inbox.recv().now_or_never().flatten()
    }

    fn popup_motion(x: i32) -> InboxMessage {
        let surface = SurfaceKind::Popup;
        let pos = Position::new(x, 0);
        message("DP-1", PointerEvent::PointerMotion { surface, pos })
    }

    /// Sends motions at x = 0..count to `module` on DP-1.
    fn burst(router: &PointerRouter, module: ModuleId, count: i32) {
        (0..count).for_each(|x| {
            send(router, module, motion("DP-1", x));
        });
    }

    #[test]
    fn a_message_reaches_only_the_module_it_names() {
        let router = PointerRouter::default();
        let mut first = router.register(ONE);
        let mut second = router.register(TWO);
        send(&router, TWO, click());
        assert_eq!(drain(&mut first), Vec::new());
        assert_eq!(drain(&mut second), vec![click()]);
    }

    #[test]
    fn a_message_for_an_unregistered_module_is_not_delivered_to_another() {
        let router = PointerRouter::default();
        let mut other = router.register(TWO);
        send(&router, ONE, click());
        assert_eq!(drain(&mut other), Vec::new());
    }

    #[test]
    fn registering_again_closes_the_previous_inbox_and_routes_to_the_new_one() {
        let router = PointerRouter::default();
        let mut old = router.register(ONE);
        let mut new = router.register(ONE);
        send(&router, ONE, click());
        assert_eq!(cranky_test_utils::block_on(old.recv()), None);
        assert_eq!(drain(&mut new), vec![click()]);
    }

    #[test]
    fn a_dropped_inbox_stops_being_a_route() {
        let router = PointerRouter::default();
        drop(router.register(ONE));
        send(&router, ONE, click());
        let mut again = router.register(ONE);
        send(&router, ONE, leave());
        assert_eq!(drain(&mut again), vec![leave()]);
    }

    #[test]
    fn a_motion_burst_folds_into_its_last_motion() {
        let router = PointerRouter::default();
        let mut inbox = router.register(ONE);
        burst(&router, ONE, 1000);
        assert_eq!(drain(&mut inbox), vec![motion("DP-1", 999)]);
    }

    #[test]
    fn discrete_events_survive_a_burst_in_order() {
        let router = PointerRouter::default();
        let mut inbox = router.register(ONE);
        let discrete = [click(), leave(), dismissed()];
        let mut expected = Vec::new();
        for pick in discrete.iter().cycle().take(100) {
            burst(&router, ONE, 50);
            send(&router, ONE, pick.clone());
            expected.push(motion("DP-1", 49));
            expected.push(pick.clone());
        }
        assert_eq!(drain(&mut inbox), expected);
    }

    #[test]
    fn motions_on_different_monitors_are_not_folded_together() {
        let router = PointerRouter::default();
        let mut inbox = router.register(ONE);
        send(&router, ONE, motion("DP-1", 1));
        send(&router, ONE, motion("DP-2", 2));
        send(&router, ONE, motion("DP-2", 3));
        let expected = vec![motion("DP-1", 1), motion("DP-2", 3)];
        assert_eq!(drain(&mut inbox), expected);
    }

    #[test]
    fn the_tap_sees_every_message_even_without_a_route() {
        let router = PointerRouter::default();
        let mut tap = router.tap();
        send(&router, ONE, motion("DP-1", 1));
        send(&router, ONE, motion("DP-1", 2));
        let (monitor, event) = motion("DP-1", 1);
        assert_eq!(tap.try_recv().ok(), Some((ONE, monitor, event)));
        let (monitor, event) = motion("DP-1", 2);
        assert_eq!(tap.try_recv().ok(), Some((ONE, monitor, event)));
    }

    #[test]
    fn motions_on_different_surfaces_are_not_folded_together() {
        let router = PointerRouter::default();
        let mut inbox = router.register(ONE);
        send(&router, ONE, motion("DP-1", 1));
        send(&router, ONE, popup_motion(2));
        send(&router, ONE, popup_motion(3));
        let expected = vec![motion("DP-1", 1), popup_motion(3)];
        assert_eq!(drain(&mut inbox), expected);
    }

    #[test]
    fn dropping_the_router_closes_the_inbox_after_its_queued_messages() {
        let router = PointerRouter::default();
        let mut inbox = router.register(ONE);
        send(&router, ONE, click());
        drop(router);
        assert_eq!(cranky_test_utils::block_on(inbox.recv()), Some(click()));
        assert_eq!(cranky_test_utils::block_on(inbox.recv()), None);
    }

    #[test]
    fn a_message_held_back_by_a_motion_survives_a_cancelled_recv() {
        let router = PointerRouter::default();
        let mut inbox = router.register(ONE);
        send(&router, ONE, motion("DP-1", 1));
        send(&router, ONE, click());
        assert_eq!(drain_one(&mut inbox), Some(motion("DP-1", 1)));
        send(&router, ONE, leave());
        assert_eq!(drain(&mut inbox), vec![click(), leave()]);
    }
}
