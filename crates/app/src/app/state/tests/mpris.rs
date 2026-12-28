//! How the app sends a control to a media player: dropped before the adapters start, logged when
//! the bus refuses it.

use super::fixtures::harness;
use crate::app::adapter_supervisor::AdapterSupervisor;
use crate::app::state::control_and_log;
use crate::app::test_fakes::FakeRegistry;
use cranky_config::domain::Config;
use cranky_dbus::ports::DisconnectedBus;
use cranky_events::signals::SignalHub;
use cranky_events::state::mpris::{
    Ability, MprisCommand, MprisControl, MprisNumber, MprisState, PlayerName, PlayerState,
};
use cranky_test_utils::{TestHome, block_on, capture_logs};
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
        drop(block_on(control_and_log(
            Arc::new(DisconnectedBus),
            control("spotify"),
            None,
        )));
    });
    assert!(logs.contains("WARN"), "{logs}");
    assert!(logs.contains("MPRIS control failed"), "{logs}");
    assert!(logs.contains("spotify"), "{logs}");
}

/// A name that cannot be a bus name is refused and logged as such, whatever the bus.
#[test]
fn a_control_for_an_invalid_player_is_logged_as_invalid() {
    let logs = capture_logs(|| {
        drop(block_on(control_and_log(
            Arc::new(DisconnectedBus),
            control("a b"),
            None,
        )));
    });
    assert!(logs.contains("not a valid MPRIS player name"), "{logs}");
}

fn number_control(
    player: &str,
    command: fn(MprisNumber) -> MprisCommand,
    value: f64,
) -> MprisControl {
    MprisControl::new(PlayerName::new(player), command(MprisNumber::new(value)))
}

/// A seek for a player the hub does not know is one warning, and nothing is sent.
#[test]
fn a_seek_for_an_unknown_player_is_logged_and_not_sent() {
    let logs = capture_logs(|| {
        let seek = number_control("ghost", MprisCommand::Seek, 10.0);
        drop(block_on(control_and_log(
            Arc::new(DisconnectedBus),
            seek,
            None,
        )));
    });
    assert_eq!(logs.matches("MPRIS control failed").count(), 1, "{logs}");
    assert!(logs.contains("is not a known MPRIS player"), "{logs}");
}

/// A volume out of range for a known player is one warning naming the value.
#[test]
fn an_out_of_range_volume_is_logged_with_its_value() {
    let mut player = PlayerState::new(PlayerName::new("spotify"));
    player.set_can_control(Ability::Able);
    player.set_volume(Some(MprisNumber::new(0.5)));
    let logs = capture_logs(|| {
        let loud = number_control("spotify", MprisCommand::SetVolume, 1.5);
        drop(block_on(control_and_log(
            Arc::new(DisconnectedBus),
            loud,
            Some(player),
        )));
    });
    assert_eq!(logs.matches("MPRIS control failed").count(), 1, "{logs}");
    assert!(logs.contains("1.5 is not a valid volume"), "{logs}");
}

/// Puts the player `spotify` at volume 0.5 on `hub`.
fn publish_spotify(hub: &SignalHub) {
    let mut player = PlayerState::new(PlayerName::new("spotify"));
    player.set_can_control(Ability::Able);
    player.set_volume(Some(MprisNumber::new(0.5)));
    let players = std::iter::once(("spotify".to_string(), player)).collect();
    hub.mpris_tx().send(MprisState::new(None, players)).unwrap();
}

fn spotify_volume(hub: &SignalHub) -> f64 {
    let state = hub.mpris_rx();
    let volume = state.borrow().players()["spotify"].volume();
    volume.unwrap().value()
}

/// The volume asked for shows at once, and the reported one comes back when the call fails.
#[test]
fn a_control_the_bus_refuses_takes_back_what_it_published() {
    let mut app = harness(Config::default(), FakeRegistry::default());
    publish_spotify(&app.hub);
    let home = TestHome::new("mpris-control");
    let bus = Arc::new(DisconnectedBus);
    let supervisor = AdapterSupervisor::new(app.hub.clone(), home.env(), bus);
    app.app.set_adapter_supervisor(supervisor);
    block_on(async {
        let louder = number_control("spotify", MprisCommand::SetVolume, 0.8);
        app.app.control_mpris(louder);
        assert!((spotify_volume(&app.hub) - 0.8).abs() < 1e-9);
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        assert!((spotify_volume(&app.hub) - 0.5).abs() < 1e-9);
    });
}
