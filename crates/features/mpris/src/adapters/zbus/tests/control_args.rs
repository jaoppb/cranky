//! How a control with a number is validated against the published player and what it sends.
use super::fake_bus::{FakeBus, mpris_name};
use crate::adapters::zbus::control::{MprisControlError, send};
use cranky_dbus::domain::{DBusArg, Interface, Member, MethodCall, QualifiedMember};
use cranky_events::state::mpris::{
    Ability, MprisCommand, MprisControl, MprisNumber, PlayerName, PlayerState, TrackId,
};

const TRACK: &str = "/org/spotify/track/1";

/// A bus where `spotify` answers calls.
fn bus() -> FakeBus {
    FakeBus {
        callable: vec![mpris_name("spotify")],
        ..FakeBus::default()
    }
}

/// A `spotify` that can seek and be controlled, 200 s into a track at volume 0.9.
fn able() -> PlayerState {
    let mut player = PlayerState::new(PlayerName::new("spotify"));
    player.set_can_seek(Ability::Able);
    player.set_can_control(Ability::Able);
    player.set_volume(Some(MprisNumber::new(0.9)));
    player.set_length(Some(MprisNumber::new(200.0)));
    player.set_track_id(Some(TrackId::new(TRACK)));
    player
}

fn number(command: fn(MprisNumber) -> MprisCommand, value: f64) -> MprisCommand {
    command(MprisNumber::new(value))
}

/// What sending `command` for `spotify` to `bus` against `player` returns.
fn sent(
    bus: &FakeBus,
    command: MprisCommand,
    player: Option<&PlayerState>,
) -> Result<(), MprisControlError> {
    let control = MprisControl::new(PlayerName::new("spotify"), command);
    cranky_test_utils::block_on(send(bus, &control, player))
}

/// The one call with arguments the bus recorded.
fn only_call(bus: &FakeBus) -> MethodCall {
    let calls = bus.calls_with_args.lock().unwrap().clone();
    let [(target, call)] = calls.as_slice() else {
        panic!("one call expected, got {calls:?}");
    };
    assert_eq!(
        target,
        "Session org.mpris.MediaPlayer2.spotify /org/mpris/MediaPlayer2"
    );
    call.clone()
}

fn player_call(member: &str, args: Vec<DBusArg>) -> MethodCall {
    let member = QualifiedMember::new(
        Interface::new("org.mpris.MediaPlayer2.Player"),
        Member::new(member),
    );
    MethodCall::new(member, args)
}

fn volume_call(volume: f64) -> MethodCall {
    let member = QualifiedMember::new(
        Interface::new("org.freedesktop.DBus.Properties"),
        Member::new("Set"),
    );
    let args = vec![
        DBusArg::Str("org.mpris.MediaPlayer2.Player".to_string()),
        DBusArg::Str("Volume".to_string()),
        DBusArg::Variant(Box::new(DBusArg::Double(volume))),
    ];
    MethodCall::new(member, args)
}

/// Asserts that `command` against `player` fails with an error `matches` and sends nothing.
fn refused(command: MprisCommand, player: Option<&PlayerState>) -> MprisControlError {
    let bus = bus();
    let error = sent(&bus, command, player).unwrap_err();
    assert!(bus.calls_with_args.lock().unwrap().is_empty(), "{error}");
    assert!(bus.calls.lock().unwrap().is_empty(), "{error}");
    error
}

#[test]
fn a_seek_sends_the_offset_in_microseconds() {
    let bus = bus();
    sent(&bus, number(MprisCommand::Seek, 10.5), Some(&able())).unwrap();
    assert_eq!(
        only_call(&bus),
        player_call("Seek", vec![DBusArg::Int64(10_500_000)])
    );
    let backwards = self::bus();
    sent(&backwards, number(MprisCommand::Seek, -10.0), Some(&able())).unwrap();
    let expected = player_call("Seek", vec![DBusArg::Int64(-10_000_000)]);
    assert_eq!(only_call(&backwards), expected);
}

#[test]
fn a_set_position_carries_the_track_id() {
    let bus = bus();
    sent(&bus, number(MprisCommand::SetPosition, 75.0), Some(&able())).unwrap();
    let args = vec![
        DBusArg::ObjectPath(TRACK.to_string()),
        DBusArg::Int64(75_000_000),
    ];
    assert_eq!(only_call(&bus), player_call("SetPosition", args));
}

#[test]
fn a_set_position_to_the_very_end_is_allowed() {
    let bus = bus();
    sent(
        &bus,
        number(MprisCommand::SetPosition, 200.0),
        Some(&able()),
    )
    .unwrap();
    assert_eq!(bus.calls_with_args.lock().unwrap().len(), 1);
}

#[test]
fn a_set_volume_writes_the_volume_property() {
    let bus = bus();
    sent(&bus, number(MprisCommand::SetVolume, 0.4), Some(&able())).unwrap();
    assert_eq!(only_call(&bus), volume_call(0.4));
}

#[test]
fn a_volume_step_is_added_to_the_known_volume_and_clamped() {
    for (delta, expected) in [(0.2, 1.0), (-0.05, 0.9 - 0.05), (-2.0, 0.0)] {
        let bus = bus();
        sent(&bus, number(MprisCommand::StepVolume, delta), Some(&able())).unwrap();
        assert_eq!(only_call(&bus), volume_call(expected), "{delta}");
    }
    let mut quiet = able();
    quiet.set_volume(Some(MprisNumber::new(0.1)));
    let bus = bus();
    sent(&bus, number(MprisCommand::StepVolume, -0.2), Some(&quiet)).unwrap();
    assert_eq!(only_call(&bus), volume_call(0.0));
}

#[test]
fn a_number_that_is_not_finite_is_refused() {
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for command in [
            MprisCommand::Seek,
            MprisCommand::SetPosition,
            MprisCommand::SetVolume,
            MprisCommand::StepVolume,
        ] {
            let error = refused(number(command, value), Some(&able()));
            assert!(
                matches!(error, MprisControlError::InvalidValue { .. }),
                "{error}"
            );
        }
    }
}

#[test]
fn a_finite_check_comes_before_the_player_is_looked_up() {
    let error = refused(number(MprisCommand::Seek, f64::NAN), None);
    assert!(matches!(
        error,
        MprisControlError::InvalidValue {
            what: "seek offset",
            ..
        }
    ));
}

#[test]
fn a_volume_outside_zero_to_one_is_refused() {
    for value in [1.01, -0.1] {
        let error = refused(number(MprisCommand::SetVolume, value), Some(&able()));
        assert!(
            matches!(error, MprisControlError::InvalidValue { what: "volume", value: given } if given.to_bits() == value.to_bits()),
            "{error}"
        );
        assert!(error.to_string().contains(&value.to_string()));
    }
}

#[test]
fn a_position_before_the_start_or_past_the_length_is_refused() {
    for value in [-1.0, 200.5] {
        let error = refused(number(MprisCommand::SetPosition, value), Some(&able()));
        assert!(
            matches!(
                error,
                MprisControlError::InvalidValue {
                    what: "position",
                    ..
                }
            ),
            "{error}"
        );
    }
}

#[test]
fn a_position_with_no_known_length_is_only_checked_for_being_negative() {
    let mut unknown = able();
    unknown.set_length(None);
    let bus = bus();
    sent(
        &bus,
        number(MprisCommand::SetPosition, 9_999.0),
        Some(&unknown),
    )
    .unwrap();
    assert_eq!(bus.calls_with_args.lock().unwrap().len(), 1);
}

#[test]
fn a_player_the_hub_does_not_know_is_refused() {
    for command in [
        number(MprisCommand::Seek, 1.0),
        number(MprisCommand::SetVolume, 0.5),
    ] {
        let error = refused(command, None);
        assert!(
            matches!(&error, MprisControlError::UnknownPlayer { player } if player == "spotify"),
            "{error}"
        );
    }
}

#[test]
fn a_player_that_cannot_seek_is_refused_for_both_seek_commands() {
    let mut player = able();
    player.set_can_seek(Ability::Unable);
    for command in [
        number(MprisCommand::Seek, 1.0),
        number(MprisCommand::SetPosition, 1.0),
    ] {
        let error = refused(command, Some(&player));
        assert!(
            matches!(error, MprisControlError::Unsupported { what: "seek", .. }),
            "{error}"
        );
    }
}

#[test]
fn a_player_that_cannot_be_controlled_or_has_no_volume_is_refused() {
    let mut uncontrolled = able();
    uncontrolled.set_can_control(Ability::Unable);
    let mut mute = able();
    mute.set_volume(None);
    for player in [uncontrolled, mute] {
        for command in [
            number(MprisCommand::SetVolume, 0.5),
            number(MprisCommand::StepVolume, 0.05),
        ] {
            let error = refused(command, Some(&player));
            assert!(
                matches!(error, MprisControlError::Unsupported { what: "volume", .. }),
                "{error}"
            );
        }
    }
}

#[test]
fn a_position_without_a_track_is_refused() {
    let mut without = able();
    without.set_track_id(None);
    let mut placeholder = able();
    placeholder.set_track_id(Some(TrackId::new(
        "/org/mpris/MediaPlayer2/TrackList/NoTrack",
    )));
    for player in [without, placeholder] {
        let error = refused(number(MprisCommand::SetPosition, 5.0), Some(&player));
        assert!(
            matches!(&error, MprisControlError::NoTrack { player } if player == "spotify"),
            "{error}"
        );
    }
}

#[test]
fn the_commands_without_a_number_ignore_the_player_state() {
    let bus = bus();
    sent(&bus, MprisCommand::Next, None).unwrap();
    assert_eq!(bus.calls.lock().unwrap().len(), 1);
    assert!(bus.calls_with_args.lock().unwrap().is_empty());
}
