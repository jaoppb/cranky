//! Tests of the built-in `drawer_toggle` module, each one run against both the Lua and the Rhai
//! script.

use super::tests::{collect_texts, find_builtin, get_test_env, render_on};
use cranky_config::domain::{
    BarConfig, BarsConfig, Config, EngineId, EngineSelection, ModuleConfig, Visibility,
};
use cranky_events::core::PointerButton;
use cranky_events::signals::{BarSite, BarState, BarStatesMap, SignalHub};
use cranky_images::domain::source::ImageSrc;
use cranky_module_runtime::ports::{AnyModulePort, BarView, InitContext};
use cranky_primitives::{BarName, DynamicValue, ModuleName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::{BarCommand, BarVerb, UiAction, VNode, VNodeKind};
use std::collections::HashMap;

const ENGINES: [&str; 2] = ["lua", "rhai"];

fn name(text: &str) -> BarName {
    BarName::new(text).unwrap()
}

/// The configuration with the bars `main`, `drawer` and `side`.
fn config() -> Config {
    let bars = ["main", "drawer", "side"].map(|bar| BarConfig::named(name(bar)));
    Config::default().with_bars(BarsConfig::new(bars.to_vec()))
}

fn module_config(engine: &str, options: &[(&str, &str)]) -> ModuleConfig {
    let options: HashMap<String, DynamicValue> = options
        .iter()
        .map(|(key, value)| {
            let value = DynamicValue::String((*value).to_string());
            ((*key).to_string(), value)
        })
        .collect();
    ModuleConfig::new(
        ModuleName::new("drawer_toggle"),
        ModuleOptions::new(options),
    )
    .with_engine(EngineSelection::Explicit(EngineId::new(engine)))
}

/// The module of `engine` initialised with `options` under [`config`], and the warnings its
/// `init` logged.
fn build_module(engine: &str, options: &[(&str, &str)]) -> (Box<dyn AnyModulePort>, String) {
    let (config, module_config) = (config(), module_config(engine, options));
    let env = get_test_env();
    let mut module = find_builtin(&env, "drawer_toggle", engine);
    let logs = cranky_test_utils::capture_logs(|| {
        let bar = BarView::default();
        let ctx = InitContext::new(&config, &bar);
        module.init(&module_config, &ctx).unwrap();
    });
    (module, logs)
}

/// What `module` renders on `DP-1` once the bar `bar` is `visibility` there.
fn rendered(module: &mut dyn AnyModulePort, (bar, visibility): (&str, Visibility)) -> VNode {
    let hub = SignalHub::new(Config::default());
    let site = BarSite::new(name(bar), MonitorId::new("DP-1"));
    let states: BarStatesMap = std::iter::once((site, BarState::new(visibility))).collect();
    hub.bars_tx().send(states).unwrap();
    let signals = module.subscriptions().to_vec();
    module.refresh(&hub, &signals);
    render_on(module, "DP-1")
}

fn texts(tree: &VNode) -> Vec<String> {
    let mut texts = Vec::new();
    collect_texts(tree, &mut texts);
    texts
}

fn classes(tree: &VNode) -> String {
    format!("{:?}", tree.class_names())
}

/// The source of the picture the button draws, when it draws one.
fn picture(tree: &VNode) -> Option<&str> {
    match tree.children().first()?.kind() {
        VNodeKind::Image { src, .. } => src.as_ref().map(ImageSrc::as_str),
        _ => None,
    }
}

fn toggled(tree: &VNode) -> Option<UiAction> {
    tree.on_click()?.get(PointerButton::Left).cloned()
}

fn toggle_of(bar: &str) -> UiAction {
    UiAction::Bar(BarCommand::new(BarVerb::Toggle, bar.into(), None))
}

#[test]
fn test_the_button_toggles_the_drawer_bar_by_default() {
    for engine in ENGINES {
        let (mut module, logs) = build_module(engine, &[]);
        let tree = rendered(module.as_mut(), ("drawer", Visibility::Hidden));
        assert_eq!(toggled(&tree), Some(toggle_of("drawer")), "{engine}");
        assert_eq!(picture(&tree), Some("embedded:cog.svg"), "{engine}");
        assert!(!classes(&tree).contains("pressed"), "{engine}");
        assert!(!logs.contains("drawer_toggle"), "{engine}: {logs}");
    }
}

/// The button holds one glyph, so a longer `icon` shows its first character, which may be more
/// than one byte (#551).
#[test]
fn test_a_long_icon_shows_only_its_first_character() {
    for engine in ENGINES {
        for (icon, shown) in [("Quick actions", "Q"), ("éclair", "é")] {
            let (mut module, _) = build_module(engine, &[("icon", icon)]);
            let tree = rendered(module.as_mut(), ("drawer", Visibility::Hidden));
            assert_eq!(texts(&tree), [shown], "{engine}");
        }
    }
}

#[test]
fn test_the_options_name_the_bar_and_the_icon() {
    for engine in ENGINES {
        let (mut module, _) = build_module(engine, &[("bar", "side"), ("icon", "S")]);
        let tree = rendered(module.as_mut(), ("side", Visibility::Shown));
        assert_eq!(toggled(&tree), Some(toggle_of("side")), "{engine}");
        assert_eq!(texts(&tree), ["S"], "{engine}");
        assert!(classes(&tree).contains("pressed"), "{engine}");
    }
}

#[test]
fn test_the_pressed_state_follows_only_its_own_bar() {
    for engine in ENGINES {
        let (mut module, _) = build_module(engine, &[]);
        let other = rendered(module.as_mut(), ("side", Visibility::Shown));
        assert!(!classes(&other).contains("pressed"), "{engine}");
        let own = rendered(module.as_mut(), ("drawer", Visibility::Shown));
        assert!(classes(&own).contains("pressed"), "{engine}");
        let hidden = rendered(module.as_mut(), ("drawer", Visibility::Hidden));
        assert!(!classes(&hidden).contains("pressed"), "{engine}");
    }
}

#[test]
fn test_a_surface_that_is_not_configured_warns_once_and_renders_nothing() {
    for engine in ENGINES {
        let (mut module, logs) = build_module(engine, &[("bar", "nope")]);
        let tree = rendered(module.as_mut(), ("drawer", Visibility::Shown));
        assert!(tree.children().is_empty(), "{engine}");
        assert!(tree.on_click().is_none(), "{engine}");
        assert_eq!(
            logs.matches("no surface called nope").count(),
            1,
            "{engine}: {logs}"
        );
    }
}

#[test]
fn test_the_cog_is_dark_while_the_drawer_shows() {
    for engine in ENGINES {
        let (mut module, _) = build_module(engine, &[]);
        let tree = rendered(module.as_mut(), ("drawer", Visibility::Shown));
        assert_eq!(picture(&tree), Some("embedded:cog-pressed.svg"), "{engine}");
    }
}

#[test]
fn test_an_icon_option_keeps_its_glyph_even_when_it_is_the_old_gear() {
    for engine in ENGINES {
        let (mut module, _) = build_module(engine, &[("icon", "\u{f0493}")]);
        let tree = rendered(module.as_mut(), ("drawer", Visibility::Hidden));
        assert_eq!(picture(&tree), None, "{engine}");
        assert_eq!(texts(&tree), ["\u{f0493}"], "{engine}");
    }
}

#[test]
fn test_the_surface_option_names_the_drawer_and_wins_over_bar() {
    for engine in ENGINES {
        for (options, target) in [
            (&[("surface", "side")][..], "side"),
            (&[("bar", "side")][..], "side"),
            (&[("bar", "drawer"), ("surface", "side")][..], "side"),
        ] {
            let (mut module, _) = build_module(engine, options);
            let tree = rendered(module.as_mut(), ("side", Visibility::Shown));

            assert_eq!(toggled(&tree), Some(toggle_of(target)), "{engine}");
            assert!(classes(&tree).contains("pressed"), "{engine}: {options:?}");
        }
    }
}
