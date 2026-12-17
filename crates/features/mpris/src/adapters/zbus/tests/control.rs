//! How a control reaches its player: the exact method on the exact name, and nothing for a name
//! that is not an MPRIS one.
use super::fake_bus::{FakeBus, mpris_name};
use crate::adapters::zbus::control::{MprisControlError, send};
use cranky_events::state::mpris::{MprisCommand, MprisControl, PlayerName};

/// A bus where only `spotify` answers calls.
fn bus() -> FakeBus {
    FakeBus {
        callable: vec![mpris_name("spotify")],
        ..FakeBus::default()
    }
}

fn control(player: &str, command: MprisCommand) -> MprisControl {
    MprisControl::new(PlayerName::new(player), command)
}

/// The one call that sending `command` to `spotify` makes, as the fake recorded it.
fn call_of(command: MprisCommand) -> String {
    let bus = bus();
    cranky_test_utils::block_on(send(&bus, &control("spotify", command), None)).unwrap();
    let calls = bus.calls.lock().unwrap().clone();
    let [call] = calls.as_slice() else {
        panic!("one call expected, got {calls:?}");
    };
    call.clone()
}

#[test]
fn each_command_calls_its_method_on_the_player() {
    let verbs = [
        (MprisCommand::PlayPause, "PlayPause"),
        (MprisCommand::Next, "Next"),
        (MprisCommand::Previous, "Previous"),
        (MprisCommand::Play, "Play"),
        (MprisCommand::Pause, "Pause"),
        (MprisCommand::Stop, "Stop"),
    ];
    let target = "Session org.mpris.MediaPlayer2.spotify /org/mpris/MediaPlayer2";
    for (command, name) in verbs {
        let call = call_of(command);
        assert!(call.starts_with(target), "{call}");
        assert!(
            call.contains("Interface(\"org.mpris.MediaPlayer2.Player\")"),
            "{call}"
        );
        assert!(call.contains(&format!("Member({name:?})")), "{call}");
    }
}

#[test]
fn a_name_that_is_not_a_bus_name_is_refused_without_a_call() {
    cranky_test_utils::block_on(async {
        let bus = bus();
        for player in ["", "a b", "a/b", "a\"; rm -rf ~"] {
            let result = send(&bus, &control(player, MprisCommand::Next), None).await;
            assert!(
                matches!(&result, Err(MprisControlError::InvalidPlayer { player: given }) if given == player),
                "{player:?}: {result:?}"
            );
        }
        assert!(bus.calls.lock().unwrap().is_empty());
    });
}

#[test]
fn a_player_that_left_the_bus_is_a_bus_error() {
    cranky_test_utils::block_on(async {
        let bus = bus();
        let result = send(&bus, &control("gone", MprisCommand::Stop), None).await;
        assert!(
            matches!(result, Err(MprisControlError::Bus(_))),
            "{result:?}"
        );
        assert_eq!(bus.calls.lock().unwrap().len(), 1);
    });
}
