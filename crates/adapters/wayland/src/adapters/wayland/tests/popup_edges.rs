//! Popups and tooltips of a bar on each edge: which way they open, the anchor rectangle they hang
//! from, how `[popup].offset` reads from the edge, and the per-bar `[bar.<name>.popup]` overrides.

use crate::adapters::wayland::floating_anchor::resolve_anchor;
use crate::adapters::wayland::floating_surface::show_floating;
use crate::adapters::wayland::popup_placement::PopupPlacement;
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::tests::fixture::positioner::{
    SET_ADJUSTMENT, SET_ANCHOR, SET_GRAVITY, SET_OFFSET, positioner_calls, positioner_requests,
};
use crate::adapters::wayland::tests::fixture::{Fake, show_request, solid};
use crate::adapters::wayland::tooltip_anchor::resolve_tooltip_anchor;
use cranky_config::domain::{
    BarConfig, BarName, BarOverrides, BarRule, BarsConfig, Config, Edge, MonitorPatterns,
    PopupConfig, PopupEmbed, PopupOverride, Visibility,
};
use cranky_events::signals::HyprlandState;
use cranky_events::state::workspaces::MonitorName;
use cranky_primitives::geometry::{Position, Rect, Size};
use cranky_primitives::{ModuleId, MonitorFocus, MonitorId, PopupOffset};
use cranky_render::layout_engine::domain::{FloatingKind, PopupTarget};
use std::collections::BTreeMap;

fn dp1() -> MonitorId {
    MonitorId::new("DP-1")
}

const EDGES: [Edge; 4] = [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right];

fn name(text: &str) -> BarName {
    BarName::new(text).expect("a valid bar name")
}

fn popup_of(bar: &str) -> FloatingKind {
    let target = PopupTarget::new(ModuleId::new(1), MonitorId::new("DP-1"));
    FloatingKind::Popup(target.with_bar(name(bar)))
}

/// A state whose config has `bars`, each with a 40 wide, 30 high surface on DP-1, and the global
/// `[popup]` at its defaults but for the `(0, 8)` offset.
fn state_of(fake: &Fake, bars: Vec<BarConfig>) -> WaylandState {
    let sites: Vec<_> = bars.iter().map(|bar| bar.name().clone()).collect();
    let config = Config::default().with_bars(BarsConfig::new(bars));
    let mut state = fake.state_with(config);
    for site in sites {
        let mut bar = fake.bar_of((site, "DP-1"), 1);
        (bar.width, bar.height) = (40, 30);
        state.bars.push(bar);
    }
    fake.requests();
    state
}

fn one_bar(fake: &Fake, edge: Edge) -> WaylandState {
    state_of(fake, vec![BarConfig::named(name("main")).with_edge(edge)])
}

fn rect_of(anchor: &crate::adapters::wayland::floating_anchor::AnchorInfo) -> [i32; 4] {
    [
        anchor.anchor_x,
        anchor.anchor_y,
        anchor.anchor_w,
        anchor.anchor_h,
    ]
}

#[test]
fn a_popup_anchors_on_the_bars_thickness_and_the_module_along_the_bar() {
    let fake = Fake::new();
    let module = Rect::new(Position::new(5, 6), Size::new(7, 8));
    let expected = [
        (Edge::Top, [5, 0, 7, 30]),
        (Edge::Bottom, [5, 0, 7, 30]),
        (Edge::Left, [0, 6, 40, 8]),
        (Edge::Right, [0, 6, 40, 8]),
    ];
    for (edge, rect) in expected {
        let state = one_bar(&fake, edge);
        let request = show_request(popup_of("main"), solid(1, 1, [0; 4]), None);
        let anchor = resolve_anchor(&state, &request.with_anchor_rect(Some(module)));
        assert_eq!(anchor.as_ref().map(rect_of), Some(rect), "{edge:?}");
        assert_eq!(
            anchor.map(|found| found.placement),
            Some(PopupPlacement::new(edge))
        );
    }
}

#[test]
fn a_panel_anchors_exactly_and_opens_as_under_a_top_bar_on_every_edge() {
    let fake = Fake::new();
    let module = Rect::new(Position::new(5, 6), Size::new(7, 8));
    for edge in EDGES {
        let state = one_bar(&fake, edge);
        let target = PopupTarget::new(ModuleId::new(1), MonitorId::new("DP-1"));
        let panel = FloatingKind::Panel(target.with_bar(name("main")));
        let request = show_request(panel, solid(1, 1, [0; 4]), None);
        let anchor =
            resolve_anchor(&state, &request.with_anchor_rect(Some(module))).expect("anchor");
        assert_eq!(rect_of(&anchor), [5, 6, 7, 8], "{edge:?}");
        assert_eq!(anchor.placement, PopupPlacement::top(), "{edge:?}");
    }
}

#[test]
fn a_tooltip_hangs_one_pixel_outside_the_bar_at_the_pointer_on_every_edge() {
    let fake = Fake::new();
    let expected = [
        (Edge::Top, [12, 30, 1, 1]),
        (Edge::Bottom, [12, -1, 1, 1]),
        (Edge::Left, [40, 14, 1, 1]),
        (Edge::Right, [-1, 14, 1, 1]),
    ];
    for (edge, rect) in expected {
        let mut state = one_bar(&fake, edge);
        state.pointer_surface = state.bars.first().map(|bar| bar.surface.clone());
        state.pointer_pos = (12.0, 14.0);
        let anchor = resolve_tooltip_anchor(&state).expect("tooltip anchor");
        assert_eq!(rect_of(&anchor), rect, "{edge:?}");
        assert_eq!(anchor.placement, PopupPlacement::new(edge), "{edge:?}");
    }
}

#[test]
fn a_popup_opens_away_from_the_edge_and_slides_along_the_bar() {
    let fake = Fake::new();
    // `xdg_positioner` anchor and gravity: top 1, bottom 2, left 3, right 4; adjustment flags:
    // slide x 1, slide y 2, flip x 4, flip y 8.
    let expected = [
        (Edge::Top, 2, 11),
        (Edge::Bottom, 1, 11),
        (Edge::Left, 4, 7),
        (Edge::Right, 3, 7),
    ];
    for (edge, side, adjustment) in expected {
        let mut state = one_bar(&fake, edge);
        let request = show_request(popup_of("main"), solid(1, 1, [0; 4]), None);
        show_floating(&mut state, &fake.queue_handle, request).expect("shown");
        let calls = positioner_calls(&fake, &state);
        for (opcode, value) in [
            (SET_ANCHOR, side),
            (SET_GRAVITY, side),
            (SET_ADJUSTMENT, adjustment),
        ] {
            assert!(
                calls.contains(&(opcode, [value, 0])),
                "{edge:?} {opcode}: {calls:?}"
            );
        }
    }
}

#[test]
fn the_configured_offset_is_a_gap_from_the_edge_whichever_edge_it_is() {
    let fake = Fake::new();
    // `[popup].offset` defaults to (0, 8): no shift, a gap of 8.
    let expected = [
        (Edge::Top, [0, 8]),
        (Edge::Bottom, [0, (-8_i32).cast_unsigned()]),
        (Edge::Left, [8, 0]),
        (Edge::Right, [(-8_i32).cast_unsigned(), 0]),
    ];
    for (edge, offset) in expected {
        let mut state = one_bar(&fake, edge);
        let request = show_request(popup_of("main"), solid(1, 1, [0; 4]), None);
        show_floating(&mut state, &fake.queue_handle, request).expect("shown");
        assert_eq!(
            positioner_requests(&fake, &state, SET_OFFSET),
            vec![offset],
            "{edge:?}"
        );
    }
}

#[test]
fn a_scripts_own_offset_shifts_along_the_bar_and_gaps_from_the_edge() {
    let fake = Fake::new();
    let mut state = one_bar(&fake, Edge::Left);
    let request = show_request(popup_of("main"), solid(1, 1, [0; 4]), None);
    let request = request.with_offset(Some(PopupOffset::new(3, 5)));
    show_floating(&mut state, &fake.queue_handle, request).expect("shown");
    assert_eq!(positioner_requests(&fake, &state, SET_OFFSET), vec![[5, 3]]);
}

#[test]
fn a_bars_popup_override_replaces_the_offset_for_that_bar_only() {
    let fake = Fake::new();
    let over = PopupOverride::new(Some(PopupOffset::new(0, 20)), None);
    let side = BarConfig::named(name("side")).with_popup(over);
    let mut state = state_of(&fake, vec![BarConfig::named(name("main")), side]);

    for (bar, gap) in [("side", 20), ("main", 8)] {
        let request = show_request(popup_of(bar), solid(1, 1, [0; 4]), None);
        show_floating(&mut state, &fake.queue_handle, request).expect("shown");
        assert_eq!(
            positioner_requests(&fake, &state, SET_OFFSET),
            vec![[0, gap]],
            "{bar}"
        );
    }
}

#[test]
fn a_bars_popup_override_replaces_the_embed_but_never_the_behavior() {
    let fake = Fake::new();
    let over = PopupOverride::new(None, Some(PopupEmbed::Subsurface));
    let side = BarConfig::named(name("side")).with_popup(over);
    let state = state_of(&fake, vec![BarConfig::named(name("main")), side]);

    assert_eq!(
        state.popup_config_for(&name("side"), &dp1()).embed(),
        PopupEmbed::Subsurface
    );
    assert_eq!(
        state.popup_config_for(&name("main"), &dp1()).embed(),
        PopupEmbed::Composite
    );
    let global = *state.hub.config_rx().borrow().popup();
    assert_eq!(
        state.popup_config_for(&name("side"), &dp1()).behavior(),
        global.behavior()
    );
    assert_eq!(
        state.popup_config_for(&name("gone"), &dp1()),
        PopupConfig::default()
    );
}

#[test]
fn a_rules_popup_override_applies_on_the_outputs_it_matches_only() {
    let fake = Fake::new();
    let over =
        BarOverrides::default().with_popup(PopupOverride::new(Some(PopupOffset::new(0, 3)), None));
    let on_dp1 = MonitorPatterns::new(vec!["DP-1".to_string()]);
    let rule = BarRule::new(on_dp1, None, over).expect("a rule with a condition");
    let side = BarConfig::named(name("side")).with_rules(vec![rule]);
    let state = state_of(&fake, vec![side]);

    let offset = |output: &str| {
        state
            .popup_config_for(&name("side"), &MonitorId::new(output))
            .offset()
    };
    assert_eq!(offset("DP-1"), PopupOffset::new(0, 3));
    assert_eq!(offset("HDMI-A-1"), PopupConfig::default().offset());
}

#[test]
fn a_hidden_bar_has_no_popup_anchor() {
    let fake = Fake::new();
    let mut state = one_bar(&fake, Edge::Left);
    let request = show_request(popup_of("main"), solid(1, 1, [0; 4]), None);
    assert!(resolve_anchor(&state, &request).is_some());

    if let Some(bar) = state.bars.first_mut() {
        bar.visibility = Visibility::Hidden;
    }
    assert!(resolve_anchor(&state, &request).is_none());
}

/// A bar `side` on the top whose rule moves it to the bottom on DP-1, or while focused.
fn moved_bar(fake: &Fake, rule: BarRule) -> WaylandState {
    let side = BarConfig::named(name("side")).with_rules(vec![rule]);
    state_of(fake, vec![side])
}

fn to_bottom() -> BarOverrides {
    BarOverrides::default().with_edge(Edge::Bottom)
}

#[test]
fn the_edge_of_a_bar_is_the_one_its_rule_resolves_on_the_output() {
    let fake = Fake::new();
    let on_dp1 = MonitorPatterns::new(vec!["DP-1".to_string()]);
    let rule = BarRule::new(on_dp1, None, to_bottom()).expect("a rule with a condition");
    let state = moved_bar(&fake, rule);
    assert_eq!(state.bar_edge(&name("side"), &dp1()), Edge::Bottom);
    assert_eq!(
        state.bar_edge(&name("side"), &MonitorId::new("HDMI-A-1")),
        Edge::Top
    );
    assert_eq!(state.bar_edge(&name("gone"), &dp1()), Edge::Top);

    let request = show_request(popup_of("side"), solid(1, 1, [0; 4]), None);
    let anchor = resolve_anchor(&state, &request).expect("anchor");
    assert_eq!(anchor.placement, PopupPlacement::new(Edge::Bottom));
}

#[test]
fn the_edge_of_a_bar_without_rules_is_its_own() {
    let fake = Fake::new();
    let state = one_bar(&fake, Edge::Left);
    assert_eq!(state.bar_edge(&name("main"), &dp1()), Edge::Left);
}

#[test]
fn a_tooltip_opens_away_from_the_resolved_edge() {
    let fake = Fake::new();
    let on_dp1 = MonitorPatterns::new(vec!["DP-1".to_string()]);
    let rule = BarRule::new(on_dp1, None, to_bottom()).expect("a rule with a condition");
    let mut state = moved_bar(&fake, rule);
    state.pointer_surface = state.bars.first().map(|bar| bar.surface.clone());
    let anchor = resolve_tooltip_anchor(&state).expect("tooltip anchor");
    assert_eq!(anchor.placement, PopupPlacement::new(Edge::Bottom));
}

#[test]
fn a_focus_rule_moves_the_edge_while_it_applies() {
    let fake = Fake::new();
    let rule = BarRule::new(None, Some(MonitorFocus::Focused), to_bottom())
        .expect("a rule with a condition");
    let state = moved_bar(&fake, rule);
    let focus_on = |monitor: &str| {
        let focused = Some(MonitorName::new(monitor));
        let hyprland = HyprlandState::new(BTreeMap::new(), BTreeMap::new(), focused);
        let _ = state.hub.hyprland_tx().send(hyprland);
    };
    focus_on("DP-1");
    assert_eq!(state.bar_edge(&name("side"), &dp1()), Edge::Bottom);
    focus_on("HDMI-A-1");
    assert_eq!(state.bar_edge(&name("side"), &dp1()), Edge::Top);
}
