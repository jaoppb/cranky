//! Tests of the `mpris_card` module: what it shows of a player, which player it picks, when it
//! polls the position and what its slider sends, each run against both the Lua and the Rhai
//! script so the two stay mirrored.

use super::tests::{collect_texts, get_test_env, init_builtin, render_on};
use cranky_config::domain::{Config, Visibility};
use cranky_events::core::PointerButton;
use cranky_events::signals::{BarSite, BarState, BarStatesMap, PositionWatch, SignalHub};
use cranky_events::state::mpris::{
    Ability, ArtUrl, MprisCommand, MprisControl, MprisNumber, MprisState, PlaybackStatus,
    PlayerName, PlayerState, TrackArtist, TrackName,
};
use cranky_module_runtime::ports::{AnyModulePort, ScriptArgs, ScriptCtx};
use cranky_mpris::adapters::zbus::MprisRequests;
use cranky_primitives::{BarName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::{NodeTag, ScriptCall, UiAction, VNode, VNodeKind};
use std::collections::HashMap;

const ENGINES: [&str; 2] = ["lua", "rhai"];

/// A player called `name` that can do everything, 75 s into the 3725 s track `Song` by `Band`.
fn able_player(name: &str) -> PlayerState {
    let mut player = PlayerState::new(PlayerName::new(name));
    player.set_status(PlaybackStatus::Playing);
    player.set_track_name(Some(TrackName::new("Song")));
    player.set_artist(Some(TrackArtist::new("Band")));
    player.set_can_seek(Ability::Able);
    player.set_can_control(Ability::Able);
    player.set_can_go_next(Ability::Able);
    player.set_can_go_previous(Ability::Able);
    player.set_position(Some(MprisNumber::new(75.0)));
    player.set_length(Some(MprisNumber::new(3725.0)));
    player
}

/// A hub with `players`, keyed by their names, none of them marked active.
fn hub_of(players: Vec<(&str, PlayerState)>) -> SignalHub {
    let players: HashMap<_, _> = players
        .into_iter()
        .map(|(name, player)| (name.to_string(), player))
        .collect();
    let hub = SignalHub::new(Config::default());
    hub.mpris_tx().send(MprisState::new(None, players)).unwrap();
    hub
}

/// Says that the bar `name` is `visibility` on DP-1.
fn publish_bar(hub: &SignalHub, name: &str, visibility: Visibility) {
    let site = BarSite::new(BarName::new(name).unwrap(), MonitorId::new("DP-1"));
    let states: BarStatesMap = std::iter::once((site, BarState::new(visibility))).collect();
    hub.bars_tx().send(states).unwrap();
}

fn refresh(module: &mut dyn AnyModulePort, hub: &SignalHub) {
    let signals = module.subscriptions().to_vec();
    module.refresh(hub, &signals);
}

fn card(engine: &str, hub: &SignalHub) -> Box<dyn AnyModulePort> {
    let env = get_test_env();
    let mut module = init_builtin(&env, ("mpris_card", engine), ModuleOptions::default());
    refresh(module.as_mut(), hub);
    module
}

/// The track and progress rows of the card on `monitor`, and the transport beside the cover.
fn rows(module: &dyn AnyModulePort, monitor: &str) -> [VNode; 3] {
    let root = render_on(module, monitor);
    let [_, body] = root.children() else {
        panic!("a band and a body: {root:?}");
    };
    let [track, progress] = body.children() else {
        panic!("two rows: {body:?}");
    };
    let transport = track.children()[1].children()[1].clone();
    [track.clone(), progress.clone(), transport]
}

/// The title and artist lines of the track row `track`.
fn lines(track: &VNode) -> Vec<String> {
    texts(&track.children()[1].children()[0])
}

fn texts(node: &VNode) -> Vec<String> {
    let mut texts = Vec::new();
    collect_texts(node, &mut texts);
    texts
}

fn classes(node: &VNode) -> String {
    format!("{:?}", node.class_names())
}

fn left_action(node: &VNode) -> Option<UiAction> {
    node.on_click()?.get(PointerButton::Left).cloned()
}

fn control_of(node: &VNode) -> MprisControl {
    match left_action(node) {
        Some(UiAction::Mpris(control)) => control,
        other => panic!("an mpris action: {other:?}"),
    }
}

fn control(player: &str, command: MprisCommand) -> MprisControl {
    MprisControl::new(PlayerName::new(player), command)
}

/// Calls the function `call` names, as a click on `monitor` or a slider event would.
fn run(module: &mut dyn AnyModulePort, call: &ScriptCall, ctx: ScriptCtx) {
    let args = ScriptArgs::new(ctx, call.bound());
    module
        .call_function_with_args(call.function(), &args)
        .unwrap();
}

/// Clicks `button` on `monitor`.
fn click(module: &mut dyn AnyModulePort, button: &VNode, monitor: &str) {
    let Some(UiAction::ScriptCall(call)) = left_action(button) else {
        panic!("a script call: {button:?}");
    };
    let ctx = ScriptCtx::click(Some(&MonitorId::new(monitor)));
    run(module, &call, ctx);
}

fn slider_call(progress: &VNode) -> ScriptCall {
    let slider = progress
        .children()
        .iter()
        .find(|child| child.tag() == NodeTag::Slider)
        .expect("a slider");
    let VNodeKind::Progress {
        slider: Some(spec), ..
    } = slider.kind()
    else {
        panic!("not a slider");
    };
    match spec.on_change() {
        Some(UiAction::ScriptCall(call)) => call.clone(),
        other => panic!("a script call: {other:?}"),
    }
}

#[test]
fn test_one_player_shows_its_cover_track_progress_and_transport() {
    let url = "https://example.org/cover.jpg";
    for engine in ENGINES {
        let mut player = able_player("Test Player");
        player.set_art_url(Some(ArtUrl::new(url)));
        let module = card(engine, &hub_of(vec![("vlc", player)]));
        let [track, progress, transport] = rows(module.as_ref(), "DP-1");
        let cover = &track.children()[0];
        assert!(matches!(cover.kind(), VNodeKind::Image { .. }), "{engine}");
        assert_eq!(lines(&track), ["Song", "Band"], "{engine}");
        let band = texts(&render_on(module.as_ref(), "DP-1").children()[0]);
        assert_eq!(band, ["NOW PLAYING", "Test Player"], "{engine}");
        assert_eq!(texts(&progress), ["1:15", "1:02:05"], "{engine}");
        let sent: Vec<_> = transport.children().iter().map(control_of).collect();
        let expected = [
            control("vlc", MprisCommand::Previous),
            control("vlc", MprisCommand::PlayPause),
            control("vlc", MprisCommand::Next),
        ];
        assert_eq!(sent, expected, "{engine}");
    }
}

/// Asserts `node` is the cover-sized box with the music glyph.
fn assert_placeholder(node: &VNode, engine: &str) {
    assert_eq!(node.tag(), NodeTag::Flex, "{engine}: {node:?}");
    assert!(classes(node).contains("cover"), "{engine}");
    assert!(classes(node).contains("placeholder"), "{engine}");
    assert_eq!(texts(node), ["󰎇"], "{engine}");
}

#[test]
fn test_no_art_shows_the_placeholder_and_art_carries_it_for_a_failed_load() {
    for engine in ENGINES {
        let module = card(engine, &hub_of(vec![("vlc", able_player("vlc"))]));
        let [track, _, _] = rows(module.as_ref(), "DP-1");
        assert_placeholder(&track.children()[0], engine);

        let mut player = able_player("vlc");
        player.set_art_url(Some(ArtUrl::new("https://example.org/a")));
        let module = card(engine, &hub_of(vec![("vlc", player)]));
        let [track, _, _] = rows(module.as_ref(), "DP-1");
        let VNodeKind::Image {
            fallback: Some(fallback),
            ..
        } = track.children()[0].kind()
        else {
            panic!("{engine}: a picture with a fallback: {track:?}");
        };
        assert_placeholder(fallback, engine);
    }
}

#[test]
fn test_the_play_pause_glyph_follows_the_status() {
    let cases = [
        (PlaybackStatus::Playing, "󰏤"),
        (PlaybackStatus::Paused, "󰐊"),
        (PlaybackStatus::Stopped, "󰐊"),
    ];
    for engine in ENGINES {
        for (status, glyph) in cases.clone() {
            let mut player = able_player("p");
            player.set_status(status);
            let module = card(engine, &hub_of(vec![("vlc", player)]));
            let [_, _, transport] = rows(module.as_ref(), "DP-1");
            assert_eq!(texts(&transport.children()[1]), [glyph], "{engine}");
        }
    }
}

#[test]
fn test_a_long_title_and_artist_are_cut_at_thirty_characters() {
    let long = "A very long song title that goes on and on";
    for engine in ENGINES {
        let mut player = able_player("p");
        player.set_track_name(Some(TrackName::new(long)));
        player.set_artist(Some(TrackArtist::new(long)));
        let module = card(engine, &hub_of(vec![("vlc", player)]));
        let [track, _, _] = rows(module.as_ref(), "DP-1");
        for line in &lines(&track) {
            assert_eq!(line.chars().count(), 30, "{engine}: {line}");
            assert!(line.ends_with('…'), "{engine}: {line}");
        }
    }
}

#[test]
fn test_a_stream_or_a_player_that_cannot_seek_shows_only_the_elapsed_time() {
    let mut stream = able_player("p");
    stream.set_length(None);
    let mut cannot_seek = able_player("p");
    cannot_seek.set_can_seek(Ability::Unable);
    for engine in ENGINES {
        for player in [stream.clone(), cannot_seek.clone()] {
            let module = card(engine, &hub_of(vec![("vlc", player)]));
            let [_, progress, _] = rows(module.as_ref(), "DP-1");
            assert_eq!(progress.children().len(), 1, "{engine}: {progress:?}");
            assert_eq!(texts(&progress), ["1:15"], "{engine}");
        }
    }
}

/// Asserts that the button `index` of the transport row is dimmed and does nothing, and that the
/// other skip button still works.
fn assert_refused(engine: &str, player: PlayerState, (refused, other): (usize, usize)) {
    let module = card(engine, &hub_of(vec![("vlc", player)]));
    let [_, _, transport] = rows(module.as_ref(), "DP-1");
    let button = &transport.children()[refused];
    assert!(classes(button).contains("disabled"), "{engine}: {button:?}");
    assert_eq!(left_action(button), None, "{engine}");
    let kept = &transport.children()[other];
    assert!(!classes(kept).contains("disabled"), "{engine}: {kept:?}");
    assert!(left_action(kept).is_some(), "{engine}");
}

#[test]
fn test_a_skip_the_player_refuses_is_disabled() {
    let mut no_next = able_player("p");
    no_next.set_can_go_next(Ability::Unable);
    let mut no_previous = able_player("p");
    no_previous.set_can_go_previous(Ability::Unable);
    for engine in ENGINES {
        assert_refused(engine, no_next.clone(), (2, 0));
        assert_refused(engine, no_previous.clone(), (0, 2));
    }
}

/// The name of the player the card shows on `monitor`.
fn shown_player(module: &dyn AnyModulePort, monitor: &str) -> String {
    let band = texts(&render_on(module, monitor).children()[0]);
    band.last().cloned().expect("the player in the band")
}

#[test]
fn test_two_players_show_arrows_that_switch_only_the_clicked_monitor() {
    for engine in ENGINES {
        let hub = hub_of(vec![("a", able_player("A")), ("b", able_player("B"))]);
        let mut module = card(engine, &hub);
        let [_, _, transport] = rows(module.as_ref(), "DP-1");
        assert_eq!(transport.children().len(), 5, "{engine}");
        assert_eq!(shown_player(module.as_ref(), "DP-1"), "A", "{engine}");
        click(module.as_mut(), &transport.children()[4], "DP-1");
        assert_eq!(shown_player(module.as_ref(), "DP-1"), "B", "{engine}");
        assert_eq!(shown_player(module.as_ref(), "DP-2"), "A", "{engine}");
        let [_, _, transport] = rows(module.as_ref(), "DP-1");
        click(module.as_mut(), &transport.children()[0], "DP-1");
        assert_eq!(shown_player(module.as_ref(), "DP-1"), "A", "{engine}");
    }
}

#[test]
fn test_the_active_player_is_shown_over_the_first_one() {
    for engine in ENGINES {
        let players = HashMap::from([
            ("a".to_string(), able_player("A")),
            ("b".to_string(), able_player("B")),
        ]);
        let hub = SignalHub::new(Config::default());
        let state = MprisState::new(Some(PlayerName::new("b")), players);
        hub.mpris_tx().send(state).unwrap();
        let module = card(engine, &hub);
        assert_eq!(shown_player(module.as_ref(), "DP-1"), "B", "{engine}");
    }
}

/// The position watch the card of `engine` asks for after a refresh with `hub`.
fn watch_after(engine: &str, hub: &SignalHub) -> Option<PositionWatch> {
    card(engine, hub).take_position_watch()
}

#[test]
fn test_the_position_is_watched_only_while_the_bar_is_visible() {
    for engine in ENGINES {
        let hub = hub_of(vec![("vlc", able_player("p"))]);
        publish_bar(&hub, "main", Visibility::Shown);
        let mut module = card(engine, &hub);
        let watch = module.take_position_watch();
        assert_eq!(watch, Some(PositionWatch::Start), "{engine}");
        publish_bar(&hub, "main", Visibility::Hidden);
        refresh(module.as_mut(), &hub);
        let watch = module.take_position_watch();
        assert_eq!(watch, Some(PositionWatch::Stop), "{engine}");
    }
}

#[test]
fn test_without_an_entry_for_its_bar_the_watch_is_held_while_there_is_a_player() {
    for engine in ENGINES {
        let hub = hub_of(vec![("vlc", able_player("p"))]);
        publish_bar(&hub, "other", Visibility::Hidden);
        assert_eq!(watch_after(engine, &hub), Some(PositionWatch::Start));
        let empty = hub_of(vec![]);
        assert_eq!(watch_after(engine, &empty), Some(PositionWatch::Stop));
    }
}

#[test]
fn test_the_slider_seeks_on_release_and_scroll_but_not_while_dragged() {
    for engine in ENGINES {
        let mut module = card(engine, &hub_of(vec![("vlc", able_player("p"))]));
        let [_, progress, _] = rows(module.as_ref(), "DP-1");
        let call = slider_call(&progress);
        let monitor = MonitorId::new("DP-1");
        run(
            module.as_mut(),
            &call,
            ScriptCtx::slider(&monitor, 100.0, "drag"),
        );
        assert_eq!(module.take_mpris_controls(), [], "{engine}");
        for (value, phase) in [(120.0, "end"), (121.0, "scroll")] {
            let ctx = ScriptCtx::slider(&monitor, value, phase);
            run(module.as_mut(), &call, ctx);
            let position = MprisCommand::SetPosition(MprisNumber::new(value));
            let expected = [control("vlc", position)];
            assert_eq!(module.take_mpris_controls(), expected, "{engine} {phase}");
        }
    }
}

/// The card shows the time a seek asked for as soon as it is published, before any report.
#[test]
fn a_requested_position_shows_before_the_player_reports_it() {
    for engine in ENGINES {
        let hub = hub_of(vec![("vlc", able_player("vlc"))]);
        let mut module = card(engine, &hub);
        cranky_test_utils::block_on(async {
            let seek = control("vlc", MprisCommand::Seek(MprisNumber::new(25.0)));
            assert!(MprisRequests::new(hub.mpris_tx()).publish(&seek).is_some());
        });
        refresh(module.as_mut(), &hub);
        let [_, progress, _] = rows(module.as_ref(), "DP-1");
        assert_eq!(texts(&progress), ["1:40", "1:02:05"], "{engine}");
    }
}
