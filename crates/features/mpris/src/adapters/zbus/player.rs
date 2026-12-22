use std::sync::Arc;
use tokio::sync::watch;
use tokio_stream::StreamExt;
use tracing::warn;

use cranky_dbus::domain::{
    BusObject, BusType, DBusValue, Destination, Interface, Path, PropertiesMap, PropertyName,
};
use cranky_dbus::ports::{DbusConnectionError, DbusConnectionPort};
use cranky_events::state::mpris::{
    Ability, ArtUrl, MprisNumber, MprisState, PlaybackStatus, PlayerName, PlayerState, TrackArtist,
    TrackId, TrackName,
};
use cranky_primitives::numeric::i64_to_f64;

pub(super) async fn add_player(
    conn: &Arc<dyn DbusConnectionPort>,
    mpris_tx: &watch::Sender<MprisState>,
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

    spawn_property_listener(conn.clone(), mpris_tx.clone(), object);

    publish_player(mpris_tx, &player_name, state);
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

/// Adds `state` under `player_name` to the published MPRIS state, making it the active
/// player when none is, and publishes the result.
fn publish_player(
    mpris_tx: &watch::Sender<MprisState>,
    player_name: &PlayerName,
    state: PlayerState,
) {
    let mut mpris_state = mpris_tx.borrow().clone();
    mpris_state.insert_player(player_name.as_str().to_string(), state);
    if mpris_state.active_player().is_none() {
        mpris_state.set_active_player(Some(player_name.clone()));
    }
    log_player_found(player_name.as_str());
    let _ = mpris_tx.send(mpris_state);
}

/// Logs that the player `name_str` was found.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_player_found(name_str: &str) {
    tracing::debug!("Found MPRIS player: {name_str}");
}

fn spawn_property_listener(
    conn: Arc<dyn DbusConnectionPort>,
    tx: watch::Sender<MprisState>,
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
            apply_player_change(&tx, dest, &changed_props);
        }
    });
}

/// Applies a change of the player interface at `dest` to its published player and publishes
/// the result; a player no longer published is left out.
fn apply_player_change(
    tx: &watch::Sender<MprisState>,
    dest: &Destination,
    changed_props: &PropertiesMap,
) {
    let mut mpris_state = tx.borrow().clone();
    let p_name = dest
        .as_str()
        .strip_prefix("org.mpris.MediaPlayer2.")
        .unwrap_or(dest.as_str());
    let Some(mut player) = mpris_state.players().get(p_name).cloned() else {
        return;
    };
    tracing::debug!("MPRIS properties changed for player: {p_name}");
    update_state_from_props(&mut player, changed_props);
    mpris_state.insert_player(p_name.to_string(), player);
    let _ = tx.send(mpris_state);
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
