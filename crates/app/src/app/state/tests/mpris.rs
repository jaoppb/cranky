//! How the app sends a control to a media player: dropped before the adapters start, logged when
//! the bus refuses it.

use super::fixtures::harness;
use crate::app::state::control_and_log;
use crate::app::test_fakes::FakeRegistry;
use cranky_config::domain::Config;
use cranky_dbus::ports::DisconnectedBus;
use cranky_events::state::mpris::{MprisCommand, MprisControl, PlayerName};
use cranky_test_utils::{block_on, capture_logs};
use std::sync::Arc;

fn control(player: &str) -> MprisControl {
    MprisControl::new(PlayerName::new(player), MprisCommand::Next)
}

/// Before the adapters start there is no bus to send on: the control is dropped with a warning.
#[test]
fn a_control_before_the_adapters_start_is_dropped_with_a_warning() {
    let app = harness(Config::default(), FakeRegistry::default()).app;
    let logs = capture_logs(|| app.control_mpris(control("spotify")));
    assert!(logs.contains("WARN"), "{logs}");
    assert!(logs.contains("MPRIS control dropped"), "{logs}");
}

/// A bus that is not connected fails the call, which is one warning naming the control.
#[test]
fn a_control_the_bus_refuses_is_logged_as_a_warning() {
    let logs = capture_logs(|| {
        block_on(control_and_log(
            Arc::new(DisconnectedBus),
            control("spotify"),
        ));
    });
    assert!(logs.contains("WARN"), "{logs}");
    assert!(logs.contains("MPRIS control failed"), "{logs}");
    assert!(logs.contains("spotify"), "{logs}");
}

/// A name that cannot be a bus name is refused and logged as such, whatever the bus.
#[test]
fn a_control_for_an_invalid_player_is_logged_as_invalid() {
    let logs = capture_logs(|| {
        block_on(control_and_log(Arc::new(DisconnectedBus), control("a b")));
    });
    assert!(logs.contains("not a valid MPRIS player name"), "{logs}");
}
