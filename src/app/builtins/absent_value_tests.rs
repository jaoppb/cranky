//! Tests of the built-in widgets that read a signal with absent values: a missing track name,
//! artist or item id.

use super::tests::{collect_texts, get_test_env, init_builtin, render_on};
use crate::shared::config::domain::Config;
use crate::shared::events::signals::SignalHub;
use crate::shared::primitives::ModuleOptions;

/// Every text the built-in `name` of `engine` renders after a refresh with `hub`.
fn rendered_texts_after(hub: &SignalHub, (name, engine): (&str, &str)) -> Vec<String> {
    let env = get_test_env();
    let mut module = init_builtin(&env, (name, engine), ModuleOptions::default());
    let signals = module.subscriptions().to_vec();
    module.refresh(hub, &signals);
    let mut texts = Vec::new();
    collect_texts(&render_on(module.as_ref(), "DP-1"), &mut texts);
    texts
}

/// A hub whose one MPRIS player has a track name and artist only where `track` and `artist` are
/// set.
fn hub_with_player(track: Option<&str>, artist: Option<&str>) -> SignalHub {
    use crate::shared::events::state::mpris::{
        MprisState, PlayerName, PlayerState, TrackArtist, TrackName,
    };
    let mut player = PlayerState::new(PlayerName::new("player"));
    player.set_track_name(track.map(TrackName::new));
    player.set_artist(artist.map(TrackArtist::new));
    let hub = SignalHub::new(Config::default());
    hub.mpris_tx()
        .send(MprisState {
            active_player: None,
            players: std::collections::HashMap::from([("player".to_string(), player)]),
        })
        .unwrap();
    hub
}

#[test]
fn test_mpris_widget_renders_without_a_track_name_or_artist() {
    // Lua only: the Rhai widget reads its `let` globals from functions, which Rhai scopes
    // cannot do, so it renders nothing whatever the player holds.
    let engine = "lua";
    let texts = rendered_texts_after(&hub_with_player(None, None), ("mpris", engine));
    assert!(texts.contains(&"Unknown".to_string()), "{texts:?}");

    let texts = rendered_texts_after(&hub_with_player(Some("Song"), None), ("mpris", engine));
    assert!(texts.contains(&"Song".to_string()), "{texts:?}");

    let texts = rendered_texts_after(&hub_with_player(None, Some("Band")), ("mpris", engine));
    assert!(texts.contains(&"Band — Unknown".to_string()), "{texts:?}");
}

/// A hub with one tray item titled `title` and without an item id, or with `item_id` when set.
fn hub_with_tray_item(title: &str, item_id: Option<&str>) -> SignalHub {
    use crate::shared::events::state::systray::{
        CreateSystrayItemCommand, Destination, ItemId, ObjectPath, SystrayAddress, SystrayItem,
        SystrayItemParams, SystrayState, Title,
    };
    let address = SystrayAddress::new(Destination::new(":1.1"), ObjectPath::new("/item"));
    let command = CreateSystrayItemCommand::new(SystrayItemParams::new(
        address.id(),
        address,
        Title::new(title),
    ))
    .with_item_id(item_id.map(ItemId::new));
    let item = SystrayItem::new(command);
    let hub = SignalHub::new(Config::default());
    let items = std::collections::BTreeMap::from([(item.id().clone(), item)]);
    hub.systray_tx().send(SystrayState::new(items)).unwrap();
    hub
}

#[test]
fn test_systray_widget_labels_an_untitled_item_without_an_id() {
    // Lua only: the Rhai synchronizer parses the systray array as a JSON object, so a Rhai
    // systray never receives items.
    let texts = rendered_texts_after(&hub_with_tray_item("", None), ("systray", "lua"));
    assert!(texts.contains(&"app".to_string()), "{texts:?}");

    let texts = rendered_texts_after(&hub_with_tray_item("", Some("id")), ("systray", "lua"));
    assert!(texts.contains(&"id".to_string()), "{texts:?}");
}
