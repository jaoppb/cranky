use super::{MenuController, MenuOwner, Session};
use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use cranky_events::state::systray::{MenuEntryId, MenuRequest, SystrayId, SystrayMenu};
use cranky_primitives::MonitorId;
use std::sync::Arc;

fn owner(item: &str, monitor: &str) -> MenuOwner {
    (SystrayId::new(item), MonitorId::new(monitor))
}

struct World {
    hub: Arc<SignalHub>,
    controller: MenuController,
}

impl World {
    fn new() -> Self {
        let hub = Arc::new(SignalHub::new(Config::default()));
        let controller = MenuController::new(Arc::clone(&hub));
        Self { hub, controller }
    }

    /// Opens a menu for `owner` and publishes it, as a session that read it does.
    fn open(&self, (item, monitor): (&str, &str)) -> Session {
        let session = self.controller.toggle(owner(item, monitor)).unwrap();
        self.publish(&session);
        session
    }

    fn publish(&self, session: &Session) {
        let menu = SystrayMenu::new(session.owner.clone(), Vec::new(), Vec::new());
        self.controller.publish(session.generation, menu);
    }

    fn published(&self) -> Option<MenuOwner> {
        let menu = self.hub.systray_menu_rx().borrow().clone()?;
        Some((menu.item().clone(), menu.monitor().clone()))
    }
}

#[test]
fn test_a_second_item_or_monitor_replaces_the_menu() {
    let world = World::new();
    let first = world.open(("a", "DP-1"));
    let _second = world.open(("b", "DP-1"));
    assert_eq!(world.published(), Some(owner("b", "DP-1")));
    // The replaced session can no longer publish or close.
    world.publish(&first);
    assert!(!world.controller.end(first.generation));
    assert_eq!(world.published(), Some(owner("b", "DP-1")));
    let _third = world.open(("b", "DP-2"));
    assert_eq!(world.published(), Some(owner("b", "DP-2")));
}

#[test]
fn test_a_click_on_the_open_item_closes_its_menu() {
    let world = World::new();
    let mut session = world.open(("a", "DP-1"));
    assert!(world.controller.toggle(owner("a", "DP-1")).is_none());
    assert_eq!(world.published(), None);
    assert!(session.requests.try_recv().is_err());
}

#[test]
fn test_requests_reach_the_open_session_and_close_ends_it() {
    let world = World::new();
    let mut session = world.open(("a", "DP-1"));
    let activate = MenuRequest::Activate(MenuEntryId::new(1));
    world.controller.request(activate);
    assert_eq!(session.requests.try_recv(), Ok(activate));
    world.controller.request(MenuRequest::Close);
    assert_eq!(world.published(), None);
    world.publish(&session);
    assert_eq!(world.published(), None);
}

#[test]
fn test_publishing_the_same_menu_again_wakes_nobody() {
    let world = World::new();
    let session = world.open(("a", "DP-1"));
    let mut watched = world.hub.systray_menu_rx();
    watched.mark_unchanged();
    world.publish(&session);
    assert!(!watched.has_changed().unwrap());
}
