//! How `update_state_from_props` folds a `GetAll` or `PropertiesChanged` map into a player.
use super::fake_bus::{metadata, props, text};
use crate::adapters::zbus::player::update_state_from_props;
use cranky_dbus::domain::{DBusValue, PropertiesMap};
use cranky_events::state::mpris::{
    Ability, ArtUrl, MprisNumber, PlaybackStatus, PlayerName, PlayerState, TrackArtist, TrackId,
    TrackName,
};

/// A player named `vlc` playing `Song` by `Artist`, with cover art `cover.png`.
fn full_player() -> PlayerState {
    let mut state = PlayerState::new(PlayerName::new("vlc"));
    state.set_status(PlaybackStatus::Playing);
    state.set_track_name(Some(TrackName::new("Song")));
    state.set_artist(Some(TrackArtist::new("Artist")));
    state.set_art_url(Some(ArtUrl::new("cover.png")));
    state
}

/// `start` after `props` is folded into it.
fn applied(mut start: PlayerState, props: &PropertiesMap) -> PlayerState {
    update_state_from_props(&mut start, props);
    start
}

/// `full_player` with its status set to `status`.
fn player_with_status(status: PlaybackStatus) -> PlayerState {
    let mut state = full_player();
    state.set_status(status);
    state
}

#[test]
fn test_playback_status_maps_each_known_word_and_falls_back_to_unknown() {
    let cases = [
        (PlaybackStatus::Unknown, "Playing", PlaybackStatus::Playing),
        (PlaybackStatus::Unknown, "Paused", PlaybackStatus::Paused),
        (PlaybackStatus::Unknown, "Stopped", PlaybackStatus::Stopped),
        (PlaybackStatus::Playing, "playing", PlaybackStatus::Unknown),
    ];
    for (start, word, expected) in cases {
        let change = props(vec![("PlaybackStatus", text(word))]);
        let state = applied(player_with_status(start), &change);
        assert_eq!(state, player_with_status(expected), "{word}");
    }
}

#[test]
fn test_a_status_that_is_not_a_string_keeps_the_previous_one() {
    let change = props(vec![("PlaybackStatus", DBusValue::Int(1))]);
    assert_eq!(applied(full_player(), &change), full_player());
}

#[test]
fn test_metadata_sets_title_first_artist_and_art_url() {
    let artists = DBusValue::Array(vec![text("First"), text("Second")]);
    let meta = metadata(vec![
        ("xesam:title", text("Title")),
        ("xesam:artist", artists),
        ("mpris:artUrl", text("art.jpg")),
    ]);
    let change = props(vec![("Metadata", meta), ("PlaybackStatus", text("Paused"))]);
    let mut expected = PlayerState::new(PlayerName::new("vlc"));
    expected.set_status(PlaybackStatus::Paused);
    expected.set_track_name(Some(TrackName::new("Title")));
    expected.set_artist(Some(TrackArtist::new("First")));
    expected.set_art_url(Some(ArtUrl::new("art.jpg")));
    let start = PlayerState::new(PlayerName::new("vlc"));
    assert_eq!(applied(start, &change), expected);
}

#[test]
fn test_metadata_entries_of_the_wrong_shape_keep_the_previous_values() {
    let shapes = [
        metadata(vec![
            ("xesam:title", DBusValue::Int(1)),
            ("mpris:artUrl", DBusValue::Null),
        ]),
        metadata(vec![("xesam:artist", DBusValue::Array(vec![]))]),
        metadata(vec![(
            "xesam:artist",
            DBusValue::Array(vec![DBusValue::Int(1), text("B")]),
        )]),
        metadata(vec![("xesam:artist", text("Not an array"))]),
    ];
    for meta in shapes {
        let change = props(vec![("Metadata", meta.clone())]);
        let mut expected = full_player();
        expected.set_art_url(None);
        assert_eq!(applied(full_player(), &change), expected, "{meta:?}");
    }
}

#[test]
fn test_metadata_that_is_not_a_dictionary_changes_nothing() {
    let change = props(vec![("Metadata", text("not a dictionary"))]);
    assert_eq!(applied(full_player(), &change), full_player());
}

#[test]
fn test_metadata_without_an_entry_keeps_that_value() {
    let change = props(vec![(
        "Metadata",
        metadata(vec![("xesam:title", text("Next"))]),
    )]);
    let mut expected = full_player();
    expected.set_art_url(None);
    expected.set_track_name(Some(TrackName::new("Next")));
    assert_eq!(applied(full_player(), &change), expected);
}

#[test]
fn test_volume_capabilities_length_and_track_id_land_in_the_state() {
    let meta = metadata(vec![
        ("mpris:length", DBusValue::Int(200_500_000)),
        ("mpris:trackid", text("/org/spotify/track/1")),
    ]);
    let change = props(vec![
        ("Metadata", meta),
        ("Volume", DBusValue::Float(0.75)),
        ("CanSeek", DBusValue::Bool(true)),
        ("CanControl", DBusValue::Bool(true)),
        ("CanGoNext", DBusValue::Bool(true)),
        ("CanGoPrevious", DBusValue::Bool(true)),
    ]);
    let state = applied(PlayerState::new(PlayerName::new("vlc")), &change);
    assert_eq!(state.volume(), Some(MprisNumber::new(0.75)));
    assert_eq!(state.length(), Some(MprisNumber::new(200.5)));
    assert_eq!(
        state.track_id().map(TrackId::as_str),
        Some("/org/spotify/track/1")
    );
    assert_eq!(state.can_seek(), Ability::Able);
    assert_eq!(state.can_control(), Ability::Able);
    assert_eq!(state.can_go_next(), Ability::Able);
    assert_eq!(state.can_go_previous(), Ability::Able);
}

#[test]
fn test_a_changed_volume_updates_only_the_volume() {
    let mut start = full_player();
    start.set_volume(Some(MprisNumber::new(0.2)));
    let change = props(vec![("Volume", DBusValue::Float(0.9))]);
    let mut expected = start.clone();
    expected.set_volume(Some(MprisNumber::new(0.9)));
    assert_eq!(applied(start, &change), expected);
}

#[test]
fn test_a_new_track_clears_the_length_and_track_id_it_does_not_carry() {
    let mut start = full_player();
    start.set_length(Some(MprisNumber::new(90.0)));
    start.set_track_id(Some(TrackId::new("/old")));
    let change = props(vec![(
        "Metadata",
        metadata(vec![("xesam:title", text("Next"))]),
    )]);
    let state = applied(start, &change);
    assert_eq!(state.length(), None);
    assert_eq!(state.track_id(), None);
}

#[test]
fn test_metadata_without_a_usable_art_url_clears_the_art() {
    let missing = metadata(vec![("xesam:album", text("Album"))]);
    let empty = metadata(vec![("mpris:artUrl", text("  "))]);
    let not_a_string = metadata(vec![("mpris:artUrl", DBusValue::Int(1))]);
    for meta in [missing, empty, not_a_string] {
        let change = props(vec![("Metadata", meta.clone())]);
        let mut expected = full_player();
        expected.set_art_url(None);
        assert_eq!(applied(full_player(), &change), expected, "{meta:?}");
    }
}

#[test]
fn test_metadata_with_a_new_art_url_replaces_the_old_one() {
    let change = props(vec![(
        "Metadata",
        metadata(vec![("mpris:artUrl", text("file:///tmp/new.png"))]),
    )]);
    let mut expected = full_player();
    expected.set_art_url(Some(ArtUrl::new("file:///tmp/new.png")));
    assert_eq!(applied(full_player(), &change), expected);
}

#[test]
fn test_properties_of_the_wrong_type_are_ignored() {
    let change = props(vec![
        ("Volume", text("loud")),
        ("CanSeek", DBusValue::Int(1)),
        ("CanControl", text("yes")),
        ("CanGoNext", DBusValue::Int(1)),
        ("CanGoPrevious", text("yes")),
    ]);
    assert_eq!(applied(full_player(), &change), full_player());
}

#[test]
fn test_each_direction_of_skipping_follows_its_own_property() {
    let mut start = full_player();
    start.set_can_go_next(Ability::Able);
    start.set_can_go_previous(Ability::Able);
    let change = props(vec![("CanGoNext", DBusValue::Bool(false))]);
    let state = applied(start, &change);
    assert_eq!(state.can_go_next(), Ability::Unable);
    assert_eq!(state.can_go_previous(), Ability::Able);
}
