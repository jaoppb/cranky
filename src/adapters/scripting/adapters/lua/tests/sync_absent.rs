//! How `LuaStateSynchronizer::sync` publishes an absent value: as `nil`, so a script's
//! `value or fallback` applies.
use super::support::api_state;
use crate::adapters::scripting::adapters::lua::sync::LuaStateSynchronizer;
use crate::shared::config::domain::Config;
use crate::shared::events::signals::{SignalHub, SignalKind};

/// A hub whose one MPRIS player has no track name, artist or album art.
fn hub_with_a_bare_player() -> SignalHub {
    use crate::shared::events::state::mpris::{MprisState, PlayerName, PlayerState};
    let hub = SignalHub::new(Config::default());
    let player = PlayerState::new(PlayerName::new("bare"));
    hub.mpris_tx()
        .send(MprisState {
            active_player: None,
            players: std::collections::HashMap::from([("bare".to_string(), player)]),
        })
        .unwrap();
    hub
}

#[test]
fn test_lua_sync_publishes_none_as_nil_so_fallbacks_apply() {
    let lua = api_state();
    LuaStateSynchronizer::sync(&lua, &hub_with_a_bare_player(), &[SignalKind::Mpris]).unwrap();
    let script = r#"
        local mpris = signals.mpris
        local player = mpris.players.bare
        return tostring(mpris.active_player == nil) .. "|" .. (player.track_name or "Unknown")
            .. "|" .. (player.artist or "") .. "|" .. tostring(player.album_art == nil)
    "#;
    assert_eq!(
        lua.load(script).eval::<String>().unwrap(),
        "true|Unknown||true"
    );
}

#[test]
fn test_lua_sync_publishes_a_none_hyprland_focus_as_nil() {
    let lua = api_state();
    let hub = SignalHub::new(Config::default());
    LuaStateSynchronizer::sync(&lua, &hub, &[SignalKind::Hyprland]).unwrap();
    let script = r#"return signals.hyprland.focused_monitor or "none""#;
    assert_eq!(lua.load(script).eval::<String>().unwrap(), "none");
}
