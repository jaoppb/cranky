//! `ui.action.mpris`, written in Lua and in Rhai, becomes the same typed action, carrying the
//! player name exactly as given.
use crate::adapters::lua::tests::support::eval_node as lua_node;
use crate::adapters::rhai::tests::support::render_body as rhai_node;
use crate::adapters::shared::mpris::ValueVerb;
use crate::adapters::{LuaEngineAdapter, RhaiEngineAdapter};
use crate::ports::ScriptEnginePort;
use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::core::PointerButton;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::mpris::{
    Ability, MprisCommand, MprisControl, MprisNumber, MprisState, PlayerName, PlayerState,
};
use cranky_module_runtime::ports::{BarView, InitContext};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{ModuleName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::{UiAction, VNode, VNodeKind};
use std::collections::HashMap;

/// The left-click action of `node`.
fn click_of(node: &VNode) -> UiAction {
    let handlers = node.on_click().expect("a click handler");
    handlers
        .get(PointerButton::Left)
        .cloned()
        .expect("a left click")
}

/// The action `ui.action.mpris.<call>` makes in Lua and in Rhai, after asserting they agree.
fn same_action(call: &str) -> UiAction {
    let from_lua = click_of(&lua_node(&format!(
        r#"return ui.text({{ text = "t", on_click = ui.action.mpris.{call} }})"#
    )));
    let from_rhai = click_of(&rhai_node(&format!(
        r#"ui.text(#{{ text: "t", on_click: ui.action.mpris.{call} }})"#
    )));
    assert_eq!(from_lua, from_rhai, "{call}");
    from_lua
}

#[test]
fn both_engines_send_each_verb_to_the_player() {
    let verbs = [
        ("play_pause", MprisCommand::PlayPause),
        ("next", MprisCommand::Next),
        ("previous", MprisCommand::Previous),
        ("play", MprisCommand::Play),
        ("pause", MprisCommand::Pause),
        ("stop", MprisCommand::Stop),
    ];
    for (verb, command) in verbs {
        let action = same_action(&format!(r#"{verb}("firefox.instance_1_42")"#));
        let control = MprisControl::new(PlayerName::new("firefox.instance_1_42"), command);
        assert_eq!(action, UiAction::Mpris(control), "{verb}");
    }
}

#[test]
fn both_engines_carry_a_name_with_a_space_and_a_quote_verbatim() {
    let action = same_action(r#"next("a b\"c")"#);
    let control = MprisControl::new(PlayerName::new("a b\"c"), MprisCommand::Next);
    assert_eq!(action, UiAction::Mpris(control));
}

#[test]
fn both_engines_send_each_verb_with_a_number_untouched() {
    let verbs: [ValueVerb; 4] = [
        ("seek", MprisCommand::Seek),
        ("set_position", MprisCommand::SetPosition),
        ("set_volume", MprisCommand::SetVolume),
        ("step_volume", MprisCommand::StepVolume),
    ];
    for (verb, command) in verbs {
        for (written, value) in [("-10.5", -10.5), ("10", 10.0), ("0.05", 0.05)] {
            let action = same_action(&format!(r#"{verb}("spotify", {written})"#));
            let control =
                MprisControl::new(PlayerName::new("spotify"), command(MprisNumber::new(value)));
            assert_eq!(action, UiAction::Mpris(control), "{verb} {written}");
        }
    }
}

/// A script of each engine that shows what it reads of a player's two skip abilities.
const LUA_SKIPS: &str = r#"
    function metadata() return { subscriptions = { "mpris" }, styles = {} } end
    function refresh() end
    function render(monitor)
        local p = signals.mpris.players.vlc
        return ui.text({ text = tostring(p.can_go_next) .. " " .. tostring(p.can_go_previous) })
    end
"#;
const RHAI_SKIPS: &str = r#"
    fn metadata() { #{ subscriptions: ["mpris"], styles: [] } }
    fn refresh() {}
    fn render(monitor) {
        let p = signals.mpris.players.vlc;
        ui.text(#{ text: p.can_go_next.to_string() + " " + p.can_go_previous.to_string() })
    }
"#;

/// What the `source` module of `engine` shows for a player that can only skip forward.
fn skips_shown(engine: &dyn ScriptEnginePort, source: &str) -> String {
    let mut player = PlayerState::new(PlayerName::new("vlc"));
    player.set_can_go_next(Ability::Able);
    let hub = SignalHub::new(Config::default());
    let players = HashMap::from([("vlc".to_string(), player)]);
    hub.mpris_tx().send(MprisState::new(None, players)).unwrap();
    let mut module = engine.load_module("skips", source).unwrap();
    let config = ModuleConfig::new(ModuleName::new("skips"), ModuleOptions::default());
    let full = Config::default();
    module
        .init(&config, &InitContext::new(&full, &BarView::default()))
        .unwrap();
    module.refresh(&hub, &[SignalKind::Mpris]);
    match module.render_on(&MonitorId::new("DP-1")).kind() {
        VNodeKind::Text { text } => text.as_str().to_string(),
        other => panic!("a text: {other:?}"),
    }
}

#[test]
fn both_engines_read_whether_a_player_can_skip_each_way() {
    assert_eq!(
        skips_shown(&LuaEngineAdapter::default(), LUA_SKIPS),
        "true false"
    );
    assert_eq!(
        skips_shown(&RhaiEngineAdapter::default(), RHAI_SKIPS),
        "true false"
    );
}
