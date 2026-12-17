//! How the position of the players is sampled, and only while a module asks for it.
use std::sync::Arc;
use std::time::Duration;

use super::fake_bus::{FakeBus, mpris_name, props, reaches};
use crate::adapters::zbus::ZbusMprisAdapter;
use cranky_config::domain::Config;
use cranky_dbus::domain::{DBusValue, Destination};
use cranky_dbus::ports::DbusConnectionPort;
use cranky_events::signals::{PositionWatch, SignalHub};
use cranky_events::state::mpris::{MprisNumber, MprisState, PlayerState};
use cranky_primitives::ModuleId;

const EVERY: Duration = Duration::from_millis(10);

/// A bus with `vlc` at `micros` microseconds, a hub, and the adapter polling every 10 ms.
async fn polling(micros: i64) -> (Arc<FakeBus>, SignalHub) {
    let mut bus = FakeBus {
        names: Some(vec![Destination::new(mpris_name("vlc"))]),
        ..FakeBus::default()
    };
    let _changes = bus.with_player(
        &mpris_name("vlc"),
        props(vec![("Position", DBusValue::Int(micros))]),
    );
    let _names = bus.with_name_changes();
    let bus = Arc::new(bus);
    let conn: Arc<dyn DbusConnectionPort> = bus.clone();
    let hub = SignalHub::new(Config::default());
    let adapter = ZbusMprisAdapter::new(conn, &hub);
    adapter.start_watching().await.unwrap();
    adapter.spawn_position_poll(EVERY);
    (bus, hub)
}

fn position_of(hub: &SignalHub) -> Option<MprisNumber> {
    hub.mpris_rx()
        .borrow()
        .players()
        .get("vlc")
        .and_then(PlayerState::position)
}

#[test]
fn a_watching_module_gets_the_position_in_seconds() {
    cranky_test_utils::block_on(async {
        let (_bus, hub) = polling(75_500_000).await;
        hub.watch_positions(ModuleId::new(1), PositionWatch::Start);
        let mut rx = hub.mpris_rx();
        let reached = reaches(&mut rx, |state| {
            state.players().get("vlc").and_then(PlayerState::position)
                == Some(MprisNumber::new(75.5))
        })
        .await;
        assert!(reached, "position never published");
    });
}

#[test]
fn with_no_watcher_the_position_is_never_read_after_startup() {
    cranky_test_utils::block_on(async {
        let (bus, hub) = polling(5_000_000).await;
        let reads = bus.reads.lock().unwrap().len();
        tokio::time::sleep(EVERY * 10).await;
        assert_eq!(bus.reads.lock().unwrap().len(), reads);
        assert_eq!(position_of(&hub), None);
    });
}

/// Whether the published `vlc` has a position.
fn has_position(state: &MprisState) -> bool {
    state
        .players()
        .get("vlc")
        .and_then(PlayerState::position)
        .is_some()
}

#[test]
fn the_positions_are_cleared_when_the_last_watcher_stops() {
    cranky_test_utils::block_on(async {
        let (_bus, hub) = polling(5_000_000).await;
        let (first, second) = (ModuleId::new(1), ModuleId::new(2));
        hub.watch_positions(first, PositionWatch::Start);
        hub.watch_positions(second, PositionWatch::Start);
        let mut rx = hub.mpris_rx();
        assert!(reaches(&mut rx, has_position).await);
        hub.watch_positions(first, PositionWatch::Stop);
        tokio::time::sleep(EVERY * 5).await;
        assert!(position_of(&hub).is_some(), "one watcher is left");
        hub.watch_positions(second, PositionWatch::Stop);
        assert!(reaches(&mut rx, |state| !has_position(state)).await);
    });
}
