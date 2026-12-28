use std::sync::Arc;
use tokio_stream::StreamExt;
use tracing::warn;

use cranky_dbus::domain::{
    BusObject, BusType, DBusSubscription, DBusValue, Destination, Interface, Member, Path,
    PropertiesMap, PropertyName,
};
use cranky_dbus::ports::{DbusConnectionError, DbusConnectionPort};
use cranky_events::state::mpris::{
    Ability, ArtUrl, MprisNumber, PlaybackStatus, PlayerName, PlayerState, TrackArtist, TrackId,
    TrackName,
};
use cranky_primitives::numeric::i64_to_f64;

use super::publisher::{Publisher, Update};
use super::requests::{MprisRequests, show};
use crate::domain::requested::Quantity;

pub(super) async fn add_player(
    conn: &Arc<dyn DbusConnectionPort>,
    publisher: &Publisher,
    dest: Destination,
) {
    let object = BusObject::new(BusType::Session, dest, Path::new("/org/mpris/MediaPlayer2"));
    let Some(props) = read_player_properties(conn, &object).await else {
        return;
    };

    let dest = object.destination().as_str();
    let player_name = PlayerName::new(dest.strip_prefix("org.mpris.MediaPlayer2.").unwrap_or(dest));
    let mut state = PlayerState::new(player_name.clone());

    update_state_from_props(&mut state, &props);

    spawn_property_listener(conn.clone(), publisher.clone(), object.clone());
    spawn_seek_listener(conn.clone(), publisher.clone(), object);

    publish_player(publisher, &player_name, state);
}

/// Reads every property of `object`'s player interface, logging and giving up when the
/// read fails.
async fn read_player_properties(
    conn: &Arc<dyn DbusConnectionPort>,
    object: &BusObject,
) -> Option<PropertiesMap> {
    let iface = Interface::new("org.mpris.MediaPlayer2.Player");
    match conn.get_all_properties(object, &iface).await {
        Ok(properties) => Some(properties),
        Err(error) => {
            log_read_failed(object.destination(), &error);
            None
        }
    }
}

/// Logs that the player at `dest` could not be read.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_read_failed(dest: &Destination, error: &DbusConnectionError) {
    warn!("Failed to read MPRIS properties for {dest:?}: {error}");
}

/// Adds `state` under `player_name` to the published MPRIS state.
fn publish_player(publisher: &Publisher, player_name: &PlayerName, state: PlayerState) {
    log_player_found(player_name.as_str());
    publisher.update(|mpris_state| {
        mpris_state.insert_player(player_name.as_str().to_string(), state);
        Update::Changed
    });
}

/// Logs that the player `name_str` was found.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_player_found(name_str: &str) {
    tracing::debug!("Found MPRIS player: {name_str}");
}

fn spawn_property_listener(
    conn: Arc<dyn DbusConnectionPort>,
    publisher: Publisher,
    object: BusObject,
) {
    tokio::spawn(async move {
        let Ok(stream) = conn.subscribe_properties_changed(&object).await else {
            return;
        };
        let dest = object.destination();
        let mut player_changes = stream
            .filter(|(changed_iface, _)| changed_iface.as_str() == "org.mpris.MediaPlayer2.Player");
        while let Some((_, changed_props)) = player_changes.next().await {
            apply_player_change(&publisher, dest, &changed_props);
        }
    });
}

/// Publishes the position each `Seeked` signal of `object` carries, until the stream ends.
fn spawn_seek_listener(conn: Arc<dyn DbusConnectionPort>, publisher: Publisher, object: BusObject) {
    tokio::spawn(async move {
        let Ok(mut seeks) = conn.subscribe_signal(seeked_of(&object)).await else {
            return;
        };
        while let Some((_, _, value)) = seeks.next().await {
            apply_seek(&publisher, object.destination(), micros_of(Some(&value)));
        }
    });
}

/// The `Seeked` signals of the player at `object`.
fn seeked_of(object: &BusObject) -> DBusSubscription {
    DBusSubscription::new(object.bus())
        .with_destination(Some(object.destination().clone()))
        .with_path(Some(object.path().clone()))
        .with_interface(Some(Interface::new("org.mpris.MediaPlayer2.Player")))
        .with_member(Some(Member::new("Seeked")))
}

/// Moves the published position of the player at `dest` to `position`, which it is at whatever
/// was asked of it; one with no position published keeps none.
fn apply_seek(publisher: &Publisher, dest: &Destination, position: Option<MprisNumber>) {
    let name = player_name_of(dest);
    let requests = publisher.requests();
    requests.tx().send_if_modified(|state| {
        let watched = state
            .players()
            .get(name)
            .is_some_and(|player| player.position().is_some());
        if !watched || position.is_none() {
            return false;
        }
        requests.drop_position(name);
        show(
            state,
            name,
            (Quantity::Position, position.map(MprisNumber::value)),
        )
    });
}

/// The name the player at `dest` is published under.
fn player_name_of(dest: &Destination) -> &str {
    dest.as_str()
        .strip_prefix("org.mpris.MediaPlayer2.")
        .unwrap_or(dest.as_str())
}

/// Applies a change of the player interface at `dest` to its published player and publishes
/// the result; a player no longer published is left out.
fn apply_player_change(publisher: &Publisher, dest: &Destination, changed_props: &PropertiesMap) {
    let p_name = player_name_of(dest);
    publisher.update(|mpris_state| {
        let Some(mut player) = mpris_state.players().get(p_name).cloned() else {
            return Update::Unchanged;
        };
        log_player_changed(p_name);
        let track = player.track_id().cloned();
        update_state_from_props(&mut player, changed_props);
        hold_requests(publisher.requests(), &mut player, changed_props);
        if track.is_some() && player.track_id() != track.as_ref() {
            drop_seek(publisher.requests(), &mut player);
        }
        mpris_state.insert_player(p_name.to_string(), player);
        Update::Changed
    });
}

/// Keeps showing the volume asked of `player` while `changed` reports another.
fn hold_requests(requests: &MprisRequests, player: &mut PlayerState, changed: &PropertiesMap) {
    if let Some(volume) = float_of(changed, "Volume") {
        let shown = requests.reported(player, (Quantity::Volume, MprisNumber::new(volume)));
        player.set_volume(Some(shown));
    }
}

/// Stops showing a position asked of `player` for the track it left.
fn drop_seek(requests: &MprisRequests, player: &mut PlayerState) {
    if let Some(last) = requests.drop_position(player.name().as_str()) {
        player.set_position(Some(last));
    }
}

/// Logs that the properties of the player `name` changed.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_player_changed(name: &str) {
    tracing::debug!("MPRIS properties changed for player: {name}");
}

pub(super) fn update_state_from_props(state: &mut PlayerState, props: &PropertiesMap) {
    apply_status(state, props);
    apply_metadata(state, props);
    apply_capabilities(state, props);
    if let Some(volume) = float_of(props, "Volume") {
        state.set_volume(Some(MprisNumber::new(volume)));
    }
}

fn apply_status(state: &mut PlayerState, props: &PropertiesMap) {
    if let Some(DBusValue::String(status)) = props.get(&PropertyName::new("PlaybackStatus")) {
        state.set_status(match status.as_str() {
            "Playing" => PlaybackStatus::Playing,
            "Paused" => PlaybackStatus::Paused,
            "Stopped" => PlaybackStatus::Stopped,
            _ => PlaybackStatus::Unknown,
        });
    }
}

/// The cover address in `value`: only a string that is not blank counts, anything else is no art.
fn art_url_of(value: Option<&DBusValue>) -> Option<ArtUrl> {
    match value {
        Some(DBusValue::String(url)) if !url.trim().is_empty() => Some(ArtUrl::new(url)),
        _ => None,
    }
}

/// Folds a `Metadata` dictionary into `state`; the length, track id and art the new dictionary
/// does not carry are cleared, as they belonged to the track before.
fn apply_metadata(state: &mut PlayerState, props: &PropertiesMap) {
    let Some(DBusValue::Dict(meta)) = props.get(&PropertyName::new("Metadata")) else {
        return;
    };
    if let Some(DBusValue::String(title)) = meta.get("xesam:title") {
        state.set_track_name(Some(TrackName::new(title)));
    }
    if let Some(DBusValue::Array(artists)) = meta.get("xesam:artist")
        && let Some(DBusValue::String(artist)) = artists.first()
    {
        state.set_artist(Some(TrackArtist::new(artist)));
    }
    state.set_art_url(art_url_of(meta.get("mpris:artUrl")));
    state.set_length(micros_of(meta.get("mpris:length")));
    let track_id = match meta.get("mpris:trackid") {
        Some(DBusValue::String(track_id)) => Some(TrackId::new(track_id)),
        _ => None,
    };
    state.set_track_id(track_id);
}

/// Records an [`Ability`] on a player.
type AbilitySetter = fn(&mut PlayerState, Ability);

/// Folds the `Can*` properties `props` carries into `state`.
fn apply_capabilities(state: &mut PlayerState, props: &PropertiesMap) {
    let capabilities: [(&str, AbilitySetter); 4] = [
        ("CanSeek", PlayerState::set_can_seek),
        ("CanControl", PlayerState::set_can_control),
        ("CanGoNext", PlayerState::set_can_go_next),
        ("CanGoPrevious", PlayerState::set_can_go_previous),
    ];
    for (name, record) in capabilities {
        if let Some(DBusValue::Bool(able)) = props.get(&PropertyName::new(name)) {
            record(state, Ability::from(*able));
        }
    }
}

fn float_of(props: &PropertiesMap, name: &str) -> Option<f64> {
    match props.get(&PropertyName::new(name)) {
        Some(DBusValue::Float(float)) => Some(*float),
        _ => None,
    }
}

/// `value` as seconds when it is an integer count of microseconds, the unit MPRIS uses for
/// lengths and positions.
pub(super) fn micros_of(value: Option<&DBusValue>) -> Option<MprisNumber> {
    match value {
        Some(DBusValue::Int(micros)) => Some(MprisNumber::new(i64_to_f64(*micros) / 1_000_000.0)),
        _ => None,
    }
}
