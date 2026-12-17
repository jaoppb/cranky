//! Validates a control against the published state of its player and builds the method call
//! that carries it out.
use cranky_dbus::domain::{DBusArg, Interface, Member, MethodCall, QualifiedMember};
use cranky_events::state::mpris::{
    Ability, MprisCommand, MprisControl, MprisNumber, PlayerState, TrackId,
};
use cranky_primitives::numeric::f64_to_i64;

use super::control::MprisControlError;

const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// What MPRIS reports as the track id of a player with no track.
const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";

/// The call that makes `player` run `control`; the commands without a number are a call with no
/// arguments and are not checked against the player.
///
/// # Errors
///
/// Fails, in this order, when the number is not finite, `player` is not known, it cannot do
/// what is asked, the number is out of range, or a position has no track to be in.
pub(super) fn plan(
    control: &MprisControl,
    player: Option<&PlayerState>,
) -> Result<MethodCall, MprisControlError> {
    let name = control.player().as_str();
    match control.command() {
        MprisCommand::Seek(offset) => seek(name, offset, player),
        MprisCommand::SetPosition(position) => set_position(name, position, player),
        MprisCommand::SetVolume(volume) => set_volume(name, volume, player),
        MprisCommand::StepVolume(delta) => step_volume(name, delta, player),
        MprisCommand::PlayPause => Ok(plain("PlayPause")),
        MprisCommand::Next => Ok(plain("Next")),
        MprisCommand::Previous => Ok(plain("Previous")),
        MprisCommand::Play => Ok(plain("Play")),
        MprisCommand::Pause => Ok(plain("Pause")),
        MprisCommand::Stop => Ok(plain("Stop")),
    }
}

fn plain(member: &str) -> MethodCall {
    MethodCall::new(
        QualifiedMember::new(Interface::new(PLAYER), Member::new(member)),
        Vec::new(),
    )
}

fn seek(
    name: &str,
    offset: MprisNumber,
    player: Option<&PlayerState>,
) -> Result<MethodCall, MprisControlError> {
    let offset = finite("seek offset", offset)?;
    can_seek(name, known(name, player)?)?;
    Ok(call(PLAYER, "Seek", vec![DBusArg::Int64(micros(offset))]))
}

fn set_position(
    name: &str,
    position: MprisNumber,
    player: Option<&PlayerState>,
) -> Result<MethodCall, MprisControlError> {
    let position = finite("position", position)?;
    let state = known(name, player)?;
    can_seek(name, state)?;
    let past_the_end = state
        .length()
        .is_some_and(|length| position > length.value());
    if position < 0.0 || past_the_end {
        return Err(invalid("position", position));
    }
    let track = state
        .track_id()
        .map(TrackId::as_str)
        .filter(|track| *track != NO_TRACK)
        .ok_or_else(|| MprisControlError::NoTrack {
            player: name.to_string(),
        })?;
    let args = vec![
        DBusArg::ObjectPath(track.to_string()),
        DBusArg::Int64(micros(position)),
    ];
    Ok(call(PLAYER, "SetPosition", args))
}

fn set_volume(
    name: &str,
    volume: MprisNumber,
    player: Option<&PlayerState>,
) -> Result<MethodCall, MprisControlError> {
    let volume = finite("volume", volume)?;
    volume_of(name, known(name, player)?)?;
    if !(0.0..=1.0).contains(&volume) {
        return Err(invalid("volume", volume));
    }
    Ok(volume_call(volume))
}

fn step_volume(
    name: &str,
    delta: MprisNumber,
    player: Option<&PlayerState>,
) -> Result<MethodCall, MprisControlError> {
    let delta = finite("volume step", delta)?;
    let current = volume_of(name, known(name, player)?)?;
    Ok(volume_call((current + delta).clamp(0.0, 1.0)))
}

/// The write of the `Volume` property to `volume`.
fn volume_call(volume: f64) -> MethodCall {
    let args = vec![
        DBusArg::Str(PLAYER.to_string()),
        DBusArg::Str("Volume".to_string()),
        DBusArg::Variant(Box::new(DBusArg::Double(volume))),
    ];
    call(PROPERTIES, "Set", args)
}

fn call(interface: &str, member: &str, args: Vec<DBusArg>) -> MethodCall {
    let member = QualifiedMember::new(Interface::new(interface), Member::new(member));
    MethodCall::new(member, args)
}

/// `value` as a plain number, when it is one.
const fn finite(what: &'static str, value: MprisNumber) -> Result<f64, MprisControlError> {
    let value = value.value();
    if value.is_finite() {
        return Ok(value);
    }
    Err(invalid(what, value))
}

const fn invalid(what: &'static str, value: f64) -> MprisControlError {
    MprisControlError::InvalidValue { what, value }
}

fn known<'state>(
    name: &str,
    player: Option<&'state PlayerState>,
) -> Result<&'state PlayerState, MprisControlError> {
    player.ok_or_else(|| MprisControlError::UnknownPlayer {
        player: name.to_string(),
    })
}

fn can_seek(name: &str, state: &PlayerState) -> Result<(), MprisControlError> {
    if state.can_seek() == Ability::Able {
        return Ok(());
    }
    Err(unsupported(name, "seek"))
}

/// The volume of `state`, when the player can be controlled and has one.
fn volume_of(name: &str, state: &PlayerState) -> Result<f64, MprisControlError> {
    if state.can_control() == Ability::Unable {
        return Err(unsupported(name, "volume"));
    }
    state
        .volume()
        .map(MprisNumber::value)
        .ok_or_else(|| unsupported(name, "volume"))
}

fn unsupported(name: &str, what: &'static str) -> MprisControlError {
    MprisControlError::Unsupported {
        player: name.to_string(),
        what,
    }
}

/// `seconds` as the whole microseconds MPRIS counts in.
fn micros(seconds: f64) -> i64 {
    f64_to_i64((seconds * 1_000_000.0).round())
}
