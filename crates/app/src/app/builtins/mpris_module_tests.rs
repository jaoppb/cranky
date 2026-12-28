//! Tests of the built-in mpris module in a vertical bar, run against the Lua and the Rhai script
//! so the two stay mirrored.

use super::tests::collect_texts;
use super::vertical_bar_helper_tests::{init_in_bar, init_worded, render_in_bar, vertical_bar};
use cranky_config::domain::{Config, Remarks};
use cranky_events::core::PointerButton;
use cranky_events::signals::SignalHub;
use cranky_events::state::mpris::{
    MprisCommand, MprisControl, MprisState, PlaybackStatus, PlayerName, PlayerState, TrackArtist,
    TrackName,
};
use cranky_module_runtime::ports::{AnyModulePort, BarView, RenderContext, ScriptArgs, ScriptCtx};
use cranky_primitives::{BarName, DynamicValue, Edge, FunctionName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::{UiAction, VNode, VNodeKind};
use std::collections::HashMap;

/// The bus name of the one player of the test hub.
const BUS_NAME: &str = "org.mpris.MediaPlayer2.test";

/// A hub with one player named `Test Player` in `status`, on the track `Song` by `Band`.
fn hub_with_player(status: PlaybackStatus) -> SignalHub {
    let mut player = PlayerState::new(PlayerName::new("Test Player"));
    player.set_status(status);
    player.set_track_name(Some(TrackName::new("Song")));
    player.set_artist(Some(TrackArtist::new("Band")));
    let players = HashMap::from([(BUS_NAME.to_string(), player)]);
    let hub = SignalHub::new(Config::default());
    hub.mpris_tx()
        .send(MprisState::new(Some(PlayerName::new(BUS_NAME)), players))
        .unwrap();
    hub
}

/// What the mpris module of `engine` renders in `bar` over `hub`.
fn render_mpris(engine: &str, hub: &SignalHub, bar: &BarView) -> VNode {
    let mut module = init_in_bar(("mpris", engine), ModuleOptions::default(), bar);
    let signals = module.subscriptions().to_vec();
    module.refresh(hub, &signals);
    render_in_bar(module.as_ref(), bar)
}

/// The texts of `tree` in order.
fn texts(tree: &VNode) -> Vec<String> {
    let mut texts = Vec::new();
    collect_texts(tree, &mut texts);
    texts
}

/// The tag, classes and texts of `tree` and of everything under it, tooltips included, ignoring
/// the ids the nodes are given on every render.
fn shape(tree: &VNode) -> String {
    let kids: Vec<_> = tree.children().iter().map(shape).collect();
    let tooltip = tree.tooltip().map(shape);
    format!(
        "{:?}.{:?}.{kids:?}.{tooltip:?}.{:?}",
        tree.tag(),
        tree.class_names(),
        texts(tree)
    )
}

/// The control a left click on `node` sends to a player.
fn left_click_control(node: &VNode) -> MprisControl {
    let handlers = node.on_click().expect("a click handler");
    match handlers.get(PointerButton::Left) {
        Some(UiAction::Mpris(control)) => control.clone(),
        other => panic!("an mpris action: {other:?}"),
    }
}

/// Asserts that the `engine` module in a bar on `edge` is one play/pause button whose tooltip is
/// the track.
fn assert_one_button_with_the_track(engine: &str, edge: Edge, hub: &SignalHub) {
    let tree = render_mpris(engine, hub, &vertical_bar(edge));
    let [button] = tree.children() else {
        panic!("one button ({engine}, {edge:?}): {tree:?}")
    };
    assert_eq!(texts(button), ["󰏤"], "{engine} {edge:?}");
    let control = left_click_control(button);
    let expected = MprisControl::new(PlayerName::new(BUS_NAME), MprisCommand::PlayPause);
    assert_eq!(control, expected, "{engine} {edge:?}");
    let tooltip = button.tooltip().expect("the track tooltip");
    let track = ["Song", "Band", "playing on Test Player."];
    assert_eq!(texts(tooltip), track, "{engine} {edge:?}");
}

/// A vertical bar shows one play/pause button whose tooltip is the track, whichever the edge.
#[test]
fn test_the_mpris_module_renders_one_button_with_the_track_as_tooltip_in_a_vertical_bar() {
    let hub = hub_with_player(PlaybackStatus::Playing);
    for engine in ["lua", "rhai"] {
        for edge in [Edge::Left, Edge::Right] {
            assert_one_button_with_the_track(engine, edge, &hub);
        }
    }
}

/// The icon follows the playback status: pause while playing, play otherwise.
#[test]
fn test_the_vertical_mpris_icon_is_play_when_paused() {
    let hub = hub_with_player(PlaybackStatus::Paused);
    for engine in ["lua", "rhai"] {
        let tree = render_mpris(engine, &hub, &vertical_bar(Edge::Left));
        assert_eq!(texts(&tree), ["󰐊"], "{engine}");
    }
}

/// Lua and Rhai render the same tree in a vertical bar, with a player and without.
#[test]
fn test_the_lua_and_the_rhai_mpris_render_the_same_tree_in_a_vertical_bar() {
    let hubs = [
        hub_with_player(PlaybackStatus::Playing),
        SignalHub::new(Config::default()),
    ];
    for hub in &hubs {
        let bar = vertical_bar(Edge::Right);
        let lua = render_mpris("lua", hub, &bar);
        let rhai = render_mpris("rhai", hub, &bar);
        assert_eq!(shape(&lua), shape(&rhai));
    }
}

/// A horizontal bar keeps the buttons and the track text, and an empty hub renders an empty
/// container in both bars.
#[test]
fn test_the_horizontal_mpris_keeps_its_buttons_and_the_empty_state_is_the_same() {
    let top = BarView::new(BarName::new("top").unwrap(), Edge::Top, 30);
    let hub = hub_with_player(PlaybackStatus::Playing);
    for engine in ["lua", "rhai"] {
        let tree = render_mpris(engine, &hub, &top);
        assert_eq!(texts(&tree), ["󰒮", "󰏤", "󰒭", "Band — Song"], "{engine}");
        let empty = SignalHub::new(Config::default());
        let horizontal = render_mpris(engine, &empty, &top);
        let vertical = render_mpris(engine, &empty, &vertical_bar(Edge::Left));
        assert!(horizontal.children().is_empty(), "{engine}");
        assert_eq!(shape(&horizontal), shape(&vertical), "{engine}");
    }
}

/// A hub with the players of `keys` (`org.<key>`, named after the key), all playing, and `active`
/// the player MPRIS reports as active.
fn hub_with_players(keys: &[&str], active: Option<&str>) -> SignalHub {
    let players = keys.iter().map(|key| {
        let mut player = PlayerState::new(PlayerName::new(*key));
        player.set_status(PlaybackStatus::Playing);
        (format!("org.{key}"), player)
    });
    let hub = SignalHub::new(Config::default());
    let state = MprisState::new(
        active.map(|key| PlayerName::new(format!("org.{key}"))),
        players.collect(),
    );
    hub.mpris_tx().send(state).unwrap();
    hub
}

/// The button of `tree` whose classes include `class`.
fn button_of<'tree>(tree: &'tree VNode, class: &str) -> &'tree VNode {
    tree.children()
        .iter()
        .find(|node| format!("{:?}", node.class_names()).contains(class))
        .expect("a button with the class")
}

/// The player the play/pause button of `module` talks to on `monitor`.
fn player_on(module: &dyn AnyModulePort, bar: &BarView, monitor: &str) -> String {
    let monitor = MonitorId::new(monitor);
    let tree = module.render(&RenderContext::new(&monitor, bar));
    let control = left_click_control(button_of(&tree, "primary"));
    assert_eq!(control.command(), MprisCommand::PlayPause);
    control.player().as_str().to_string()
}

/// Clicks the cycle button `function` of `module` on `monitor`.
fn cycle_on(module: &mut dyn AnyModulePort, function: &str, monitor: &str) {
    let ctx = ScriptCtx::click(Some(&MonitorId::new(monitor)));
    module
        .call_function_with_args(&FunctionName::new(function), &ScriptArgs::new(ctx, &[]))
        .unwrap();
}

/// A fresh mpris module of `engine` in `bar`, refreshed over `hub`.
fn mpris_over(engine: &str, bar: &BarView, hub: &SignalHub) -> Box<dyn AnyModulePort> {
    let mut module = init_in_bar(("mpris", engine), ModuleOptions::default(), bar);
    let signals = module.subscriptions().to_vec();
    module.refresh(hub, &signals);
    module
}

fn top_bar() -> BarView {
    BarView::new(BarName::new("top").unwrap(), Edge::Top, 30)
}

/// The cycle buttons switch the player the controls talk to, and wrap around, in both engines.
#[test]
fn test_the_mpris_cycle_buttons_switch_and_wrap_the_active_player_lua_and_rhai() {
    let top = top_bar();
    let hub = hub_with_players(&["a", "b"], None);
    for engine in ["lua", "rhai"] {
        let mut module = mpris_over(engine, &top, &hub);
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-1"),
            "org.a",
            "{engine}"
        );
        for (function, expected) in [
            ("cycle_next", "org.b"),
            ("cycle_next", "org.a"),
            ("cycle_prev", "org.b"),
        ] {
            cycle_on(module.as_mut(), function, "DP-1");
            let player = player_on(module.as_ref(), &top, "DP-1");
            assert_eq!(player, expected, "{engine} {function}");
        }
    }
}

/// A player whose bus name sorts before the chosen one appearing keeps the chosen one selected.
#[test]
fn test_an_earlier_sorting_player_appearing_keeps_the_selected_player_lua_and_rhai() {
    let top = top_bar();
    for engine in ["lua", "rhai"] {
        let hub = hub_with_players(&["b", "c"], None);
        let mut module = mpris_over(engine, &top, &hub);
        cycle_on(module.as_mut(), "cycle_next", "DP-1");
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-1"),
            "org.c",
            "{engine}"
        );
        let hub = hub_with_players(&["a", "b", "c"], None);
        let signals = module.subscriptions().to_vec();
        module.refresh(&hub, &signals);
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-1"),
            "org.c",
            "{engine}"
        );
        cycle_on(module.as_mut(), "cycle_prev", "DP-1");
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-1"),
            "org.b",
            "{engine}"
        );
    }
}

/// Refreshes `module` over a hub with `keys` on the bus and `active` the active one, and returns the
/// player DP-1 then shows.
fn player_after_refresh(
    module: &mut dyn AnyModulePort,
    bar: &BarView,
    (keys, active): (&[&str], Option<&str>),
) -> String {
    let hub = hub_with_players(keys, active);
    let signals = module.subscriptions().to_vec();
    module.refresh(&hub, &signals);
    player_on(module, bar, "DP-1")
}

/// Removing the selected player falls back to the active one, else the first, never a stale name.
#[test]
fn test_removing_the_selected_player_falls_back_to_a_defined_player_lua_and_rhai() {
    let top = top_bar();
    for engine in ["lua", "rhai"] {
        let hub = hub_with_players(&["a", "b", "c"], Some("c"));
        let mut module = mpris_over(engine, &top, &hub);
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-1"),
            "org.c",
            "{engine}"
        );
        cycle_on(module.as_mut(), "cycle_next", "DP-1");
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-1"),
            "org.a",
            "{engine}"
        );
        let with_active = player_after_refresh(module.as_mut(), &top, (&["b", "c"], Some("c")));
        assert_eq!(with_active, "org.c", "{engine}");
        let first = player_after_refresh(module.as_mut(), &top, (&["b", "d"], None));
        assert_eq!(first, "org.b", "{engine}");
    }
}

/// A picked player that leaves the bus and comes back is shown again, over the active one.
#[test]
fn test_a_returning_player_is_picked_again_lua_and_rhai() {
    let top = top_bar();
    for engine in ["lua", "rhai"] {
        let hub = hub_with_players(&["a", "b"], Some("a"));
        let mut module = mpris_over(engine, &top, &hub);
        cycle_on(module.as_mut(), "cycle_next", "DP-1");
        let gone = player_after_refresh(module.as_mut(), &top, (&["a"], Some("a")));
        assert_eq!(gone, "org.a", "{engine}");
        let back = player_after_refresh(module.as_mut(), &top, (&["a", "b"], Some("a")));
        assert_eq!(back, "org.b", "{engine}");
    }
}

/// Cycling on one monitor leaves the player shown on another unchanged.
#[test]
fn test_cycling_on_one_monitor_leaves_the_other_monitor_unchanged_lua_and_rhai() {
    let top = top_bar();
    let hub = hub_with_players(&["a", "b", "c"], None);
    for engine in ["lua", "rhai"] {
        let mut module = mpris_over(engine, &top, &hub);
        cycle_on(module.as_mut(), "cycle_next", "DP-2");
        cycle_on(module.as_mut(), "cycle_next", "DP-1");
        cycle_on(module.as_mut(), "cycle_next", "DP-1");
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-1"),
            "org.c",
            "{engine}"
        );
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-2"),
            "org.b",
            "{engine}"
        );
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-3"),
            "org.a",
            "{engine}"
        );
    }
}

/// A hub with one player named `Test Player` in `status`, saying nothing of its track.
fn hub_with_untitled(status: PlaybackStatus) -> SignalHub {
    let mut player = PlayerState::new(PlayerName::new("Test Player"));
    player.set_status(status);
    let players = HashMap::from([(BUS_NAME.to_string(), player)]);
    let hub = SignalHub::new(Config::default());
    hub.mpris_tx()
        .send(MprisState::new(Some(PlayerName::new(BUS_NAME)), players))
        .unwrap();
    hub
}

/// The track text and its class and tooltip lines, under `remarks`.
fn track_shown(engine: &str, hub: &SignalHub, remarks: Remarks) -> (String, bool, Vec<String>) {
    let mut module = init_worded(("mpris", engine), remarks);
    let signals = module.subscriptions().to_vec();
    module.refresh(hub, &signals);
    let tree = render_in_bar(module.as_ref(), &top_bar());
    let track = tree.children().last().expect("the track text");
    let dimmed = format!("{:?}", track.class_names()).contains("paused");
    let tooltip = track.tooltip().expect("the track tooltip");
    (texts(track).swap_remove(0), dimmed, texts(tooltip))
}

#[test]
fn test_a_track_that_is_not_playing_is_dimmed_and_says_where_lua_and_rhai() {
    use PlaybackStatus::{Paused, Playing, Stopped};
    for engine in ["lua", "rhai"] {
        for (status, dimmed, line) in [
            (Playing, false, "playing on Test Player."),
            (Paused, true, "paused on Test Player. good."),
            (Stopped, true, "stopped on Test Player."),
        ] {
            let hub = hub_with_player(status);
            let (_, class, tooltip) = track_shown(engine, &hub, Remarks::Shown);
            assert_eq!(class, dimmed, "{engine}");
            assert_eq!(tooltip.last().map(String::as_str), Some(line), "{engine}");
        }
        let hub = hub_with_player(Paused);
        let (_, _, tooltip) = track_shown(engine, &hub, Remarks::Hidden);
        assert_eq!(
            tooltip.last().map(String::as_str),
            Some("paused on Test Player.")
        );
    }
}

#[test]
fn test_a_track_with_no_title_or_artist_is_unknown_lua_and_rhai() {
    let hub = hub_with_untitled(PlaybackStatus::Playing);
    for engine in ["lua", "rhai"] {
        for (remarks, title) in [
            (Remarks::Shown, "unknown track. it did not say."),
            (Remarks::Hidden, "unknown track"),
        ] {
            let (text, _, tooltip) = track_shown(engine, &hub, remarks);
            assert_eq!(text, "unknown track", "{engine}");
            let expected = [title, "unknown artist", "playing on Test Player."];
            assert_eq!(tooltip, expected, "{engine}");
        }
    }
}

/// The tooltips of the buttons of the horizontal module, under `remarks`.
fn button_tooltips(engine: &str, hub: &SignalHub, remarks: Remarks) -> Vec<String> {
    let mut module = init_worded(("mpris", engine), remarks);
    let signals = module.subscriptions().to_vec();
    module.refresh(hub, &signals);
    let tree = render_in_bar(module.as_ref(), &top_bar());
    tree.children()
        .iter()
        .filter(|node| format!("{:?}", node.class_names()).contains("button"))
        .filter_map(|node| node.tooltip())
        .flat_map(texts)
        .collect()
}

#[test]
fn test_the_button_tooltips_say_their_remark_only_while_remarks_are_on_lua_and_rhai() {
    let playing = hub_with_player(PlaybackStatus::Playing);
    let paused = hub_with_player(PlaybackStatus::Paused);
    for engine in ["lua", "rhai"] {
        assert_eq!(
            button_tooltips(engine, &playing, Remarks::Shown),
            [
                "previous track. again.",
                "pause. good.",
                "next track. this one too?"
            ],
            "{engine}"
        );
        assert_eq!(
            button_tooltips(engine, &paused, Remarks::Hidden),
            ["previous track.", "play.", "next track."],
            "{engine}"
        );
    }
}

/// A hub with one playing player on the track `title` by `artist`.
fn hub_with_track(artist: &str, title: &str) -> SignalHub {
    let mut player = PlayerState::new(PlayerName::new("Test Player"));
    player.set_status(PlaybackStatus::Playing);
    player.set_track_name(Some(TrackName::new(title)));
    player.set_artist(Some(TrackArtist::new(artist)));
    let players = HashMap::from([(BUS_NAME.to_string(), player)]);
    let hub = SignalHub::new(Config::default());
    hub.mpris_tx()
        .send(MprisState::new(Some(PlayerName::new(BUS_NAME)), players))
        .unwrap();
    hub
}

/// A track longer than 30 characters with multibyte ones is cut after its 29th character and
/// gets `…`, never inside a character, so Lua and Rhai show the same non-empty text.
#[test]
fn test_a_long_multibyte_track_is_cut_by_character_lua_and_rhai() {
    let title = format!("x{}", "東京の夜".repeat(6));
    let full = format!("Ñandú — {title}");
    let expected = format!("{}…", full.chars().take(29).collect::<String>());
    let hub = hub_with_track("Ñandú", &title);
    let top = BarView::new(BarName::new("top").unwrap(), Edge::Top, 30);
    for engine in ["lua", "rhai"] {
        let shown = texts(&render_mpris(engine, &hub, &top));
        assert_eq!(shown.last(), Some(&expected), "{engine}: {shown:?}");
    }
}

/// A multibyte track of exactly 30 characters is shown whole in both engines, though it is far
/// more than 30 bytes.
#[test]
fn test_a_multibyte_track_of_thirty_characters_is_not_cut_lua_and_rhai() {
    let title = "東".repeat(22);
    let full = format!("Ñandú — {title}");
    assert_eq!(full.chars().count(), 30);
    let hub = hub_with_track("Ñandú", &title);
    let top = BarView::new(BarName::new("top").unwrap(), Edge::Top, 30);
    for engine in ["lua", "rhai"] {
        let shown = texts(&render_mpris(engine, &hub, &top));
        assert_eq!(shown.last(), Some(&full), "{engine}: {shown:?}");
    }
}

/// The left-click action of `node`, if it has one.
fn left_action(node: &VNode) -> Option<&UiAction> {
    node.on_click()?.get(PointerButton::Left)
}

/// What the two cycle buttons of `tree`, its buttons that call the script, call, in order.
fn cycle_calls(tree: &VNode) -> Vec<String> {
    tree.children()
        .iter()
        .filter_map(|node| match left_action(node) {
            Some(UiAction::ScriptCall(call)) => Some(format!("{call:?}")),
            _ => None,
        })
        .filter(|call| call.contains("cycle_"))
        .collect()
}

/// The commands the buttons of `tree` send to a player, in order.
fn transport_controls(tree: &VNode) -> Vec<MprisControl> {
    tree.children()
        .iter()
        .filter(|node| format!("{:?}", node.class_names()).contains("button"))
        .filter(|node| !matches!(left_action(node), Some(UiAction::ScriptCall(_))))
        .map(left_click_control)
        .collect()
}

/// The horizontal buttons send previous, play/pause and next to the shown player, and the cycle
/// buttons call the module's own functions, in both engines.
#[test]
fn test_the_horizontal_mpris_buttons_send_typed_controls_and_cycle_by_script_call() {
    let top = top_bar();
    let hub = hub_with_players(&["a", "b"], Some("a"));
    let commands = [
        MprisCommand::Previous,
        MprisCommand::PlayPause,
        MprisCommand::Next,
    ];
    for engine in ["lua", "rhai"] {
        let module = mpris_over(engine, &top, &hub);
        let tree = render_in_bar(module.as_ref(), &top);
        let expected = commands.map(|command| MprisControl::new(PlayerName::new("org.a"), command));
        assert_eq!(transport_controls(&tree), expected, "{engine}");
        let primary = left_click_control(button_of(&tree, "primary"));
        assert_eq!(primary.command(), MprisCommand::PlayPause, "{engine}");
        let cycles = cycle_calls(&tree);
        assert_eq!(cycles.len(), 2, "{engine}");
        assert!(cycles[0].contains("cycle_prev"), "{engine}: {cycles:?}");
        assert!(cycles[1].contains("cycle_next"), "{engine}: {cycles:?}");
    }
}

/// Whether `node` or anything under it, tooltip included, runs a shell command on a click.
fn has_exec(node: &VNode) -> bool {
    let buttons = [
        PointerButton::Left,
        PointerButton::Middle,
        PointerButton::Right,
    ];
    let own = buttons.iter().any(|&button| {
        let action = node.on_click().and_then(|handlers| handlers.get(button));
        matches!(action, Some(UiAction::Exec(_)))
    });
    own || node.children().iter().any(has_exec) || node.tooltip().is_some_and(has_exec)
}

/// No node the module renders runs a shell command, in either engine and either orientation.
#[test]
fn test_the_mpris_module_builds_no_exec_action() {
    let hub = hub_with_player(PlaybackStatus::Playing);
    for engine in ["lua", "rhai"] {
        for bar in [top_bar(), vertical_bar(Edge::Left)] {
            let tree = render_mpris(engine, &hub, &bar);
            assert!(!has_exec(&tree), "{engine} {:?}", bar.edge());
        }
    }
}

/// Calls `function` of `module` as a click on `monitor`.
fn click_function(module: &mut dyn AnyModulePort, function: &str, monitor: &str) {
    cycle_on(module, function, monitor);
}

/// The mpris popup `module` renders on `monitor` in `bar`: the instance and `player` option of
/// the `mpris_popup` it embeds, if it embeds one.
fn popup_player(module: &dyn AnyModulePort, bar: &BarView, monitor: &str) -> Option<String> {
    let monitor = MonitorId::new(monitor);
    let tree = module.render(&RenderContext::new(&monitor, bar));
    let popup = tree.popup()?;
    let VNodeKind::Module {
        name,
        instance_id,
        options,
    } = popup.content().kind()
    else {
        panic!("a module in the popup: {:?}", popup.content());
    };
    assert_eq!(name.as_str(), "mpris_popup");
    let instance = instance_id.as_ref()?.as_str().to_string();
    let player = options.get("player").cloned();
    assert_eq!(
        player,
        Some(DynamicValue::from(instance.as_str())),
        "the instance is the player"
    );
    Some(instance)
}

/// A click on the track text opens the popup on that monitor only, of the player that monitor
/// shows, and a second click closes it.
#[test]
fn test_clicking_the_track_toggles_the_popup_on_that_monitor_only_lua_and_rhai() {
    let top = top_bar();
    let hub = hub_with_players(&["a", "b"], Some("a"));
    for engine in ["lua", "rhai"] {
        let mut module = mpris_over(engine, &top, &hub);
        assert_eq!(
            popup_player(module.as_ref(), &top, "DP-1"),
            None,
            "{engine}"
        );

        click_function(module.as_mut(), "toggle_popup", "DP-1");
        let open = popup_player(module.as_ref(), &top, "DP-1");
        assert_eq!(open.as_deref(), Some("org.a"), "{engine}");
        assert_eq!(
            popup_player(module.as_ref(), &top, "DP-2"),
            None,
            "{engine}"
        );

        click_function(module.as_mut(), "toggle_popup", "DP-1");
        assert_eq!(
            popup_player(module.as_ref(), &top, "DP-1"),
            None,
            "{engine}"
        );
    }
}

/// The track text is what a click on the module toggles the popup from, and it keeps its tooltip.
#[test]
fn test_the_track_text_calls_toggle_popup_and_keeps_its_tooltip_lua_and_rhai() {
    let top = top_bar();
    let hub = hub_with_players(&["a"], Some("a"));
    for engine in ["lua", "rhai"] {
        let module = mpris_over(engine, &top, &hub);
        let tree = render_in_bar(module.as_ref(), &top);
        let track = tree.children().last().expect("the track text");
        assert!(
            format!("{:?}", track.class_names()).contains("track-info"),
            "{engine}"
        );
        assert!(track.tooltip().is_some(), "{engine}");
        let Some(UiAction::ScriptCall(call)) = left_action(track) else {
            panic!("{engine}: a script call");
        };
        assert!(format!("{call:?}").contains("toggle_popup"), "{engine}");
    }
}

/// The popup follows the player its monitor shows when the player is cycled.
#[test]
fn test_the_popup_follows_a_cycle_lua_and_rhai() {
    let top = top_bar();
    let hub = hub_with_players(&["a", "b"], Some("a"));
    for engine in ["lua", "rhai"] {
        let mut module = mpris_over(engine, &top, &hub);
        click_function(module.as_mut(), "toggle_popup", "DP-1");
        click_function(module.as_mut(), "cycle_next", "DP-1");
        let open = popup_player(module.as_ref(), &top, "DP-1");
        assert_eq!(open.as_deref(), Some("org.b"), "{engine}");
    }
}

/// An open popup moves with the active player while its monitor has picked none.
#[test]
fn test_the_popup_follows_the_active_player_lua_and_rhai() {
    let top = top_bar();
    for engine in ["lua", "rhai"] {
        let hub = hub_with_players(&["a", "b"], Some("a"));
        let mut module = mpris_over(engine, &top, &hub);
        click_function(module.as_mut(), "toggle_popup", "DP-1");
        player_after_refresh(module.as_mut(), &top, (&["a", "b"], Some("b")));
        let open = popup_player(module.as_ref(), &top, "DP-1");
        assert_eq!(open.as_deref(), Some("org.b"), "{engine}");
    }
}

/// Dismissing the popup closes it on that monitor only.
#[test]
fn test_dismissing_the_popup_closes_it_on_that_monitor_lua_and_rhai() {
    let top = top_bar();
    let hub = hub_with_players(&["a"], Some("a"));
    for engine in ["lua", "rhai"] {
        let mut module = mpris_over(engine, &top, &hub);
        click_function(module.as_mut(), "toggle_popup", "DP-1");
        click_function(module.as_mut(), "toggle_popup", "DP-2");
        click_function(module.as_mut(), "on_popup_dismiss", "DP-1");
        assert_eq!(
            popup_player(module.as_ref(), &top, "DP-1"),
            None,
            "{engine}"
        );
        assert!(
            popup_player(module.as_ref(), &top, "DP-2").is_some(),
            "{engine}"
        );
    }
}

/// In a vertical bar a right click on the icon toggles the popup, and a left click still plays or
/// pauses.
#[test]
fn test_the_vertical_icon_opens_the_popup_on_a_right_click_lua_and_rhai() {
    let hub = hub_with_player(PlaybackStatus::Playing);
    let bar = vertical_bar(Edge::Left);
    for engine in ["lua", "rhai"] {
        let mut module = mpris_over(engine, &bar, &hub);
        let tree = render_in_bar(module.as_ref(), &bar);
        let [button] = tree.children() else {
            panic!("{engine}: one button");
        };
        let expected = MprisControl::new(PlayerName::new(BUS_NAME), MprisCommand::PlayPause);
        assert_eq!(left_click_control(button), expected, "{engine}");
        let right = button
            .on_click()
            .and_then(|handlers| handlers.get(PointerButton::Right));
        let Some(UiAction::ScriptCall(call)) = right else {
            panic!("{engine}: a script call on a right click");
        };
        assert!(format!("{call:?}").contains("toggle_popup"), "{engine}");

        click_function(module.as_mut(), "toggle_popup", "DP-1");
        assert_eq!(
            popup_player(module.as_ref(), &bar, "DP-1").as_deref(),
            Some(BUS_NAME),
            "{engine}"
        );
    }
}

/// No popup is drawn while no player is shown, though the monitor asked for it.
#[test]
fn test_no_player_means_no_popup_lua_and_rhai() {
    let top = top_bar();
    let hub = SignalHub::new(Config::default());
    for engine in ["lua", "rhai"] {
        let mut module = mpris_over(engine, &top, &hub);
        click_function(module.as_mut(), "toggle_popup", "DP-1");
        assert_eq!(
            popup_player(module.as_ref(), &top, "DP-1"),
            None,
            "{engine}"
        );
    }
}

/// The position watch `module` leaves after `function` is clicked on `monitor`.
fn watch_after(
    module: &mut dyn AnyModulePort,
    function: &str,
    monitor: &str,
) -> Option<cranky_events::signals::PositionWatch> {
    click_function(module, function, monitor);
    module.take_position_watch()
}

/// The positions are polled only while some monitor shows the popup.
#[test]
fn test_the_position_is_watched_only_while_a_popup_is_open_lua_and_rhai() {
    use cranky_events::signals::PositionWatch::{Start, Stop};
    let top = top_bar();
    let hub = hub_with_players(&["a"], Some("a"));
    for engine in ["lua", "rhai"] {
        let mut module = mpris_over(engine, &top, &hub);
        assert_eq!(module.take_position_watch(), None, "{engine}");
        let module = module.as_mut();
        assert_eq!(watch_after(module, "toggle_popup", "DP-1"), Some(Start));
        assert_eq!(watch_after(module, "toggle_popup", "DP-2"), Some(Start));
        assert_eq!(watch_after(module, "on_popup_dismiss", "DP-1"), Some(Start));
        assert_eq!(watch_after(module, "toggle_popup", "DP-2"), Some(Stop));
    }
}
