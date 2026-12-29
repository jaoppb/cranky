//! Tests of which copy of a module wins under each `[resolution]`: the module `clock` exists as
//! Rhai in the user directory and as Lua and Rhai in the assets directory.

use super::*;
use cranky_config::domain::{EngineId, EngineSelection, ModuleConfig};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{ModuleName, ModuleOptions, MonitorId};
use cranky_test_utils::TestHome;
use std::fs;

fn write(dir: &Path, file: &str, text: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(file), text).unwrap();
}

fn lua_text(text: &str) -> String {
    format!("function render(monitor) return ui.text(\"{text}\") end")
}

fn rhai_text(text: &str) -> String {
    format!("fn render(monitor) {{ ui.text(\"{text}\") }}")
}

/// A home with the three copies of `clock` described above.
fn home_with_copies(label: &str) -> TestHome {
    let home = TestHome::new(label);
    let user = home.config_dir().as_path().join("modules");
    let modules = home.assets_path().join("modules");
    write(&user, "clock.rhai", &rhai_text("user-rhai"));
    write(&modules, "clock.lua", &lua_text("assets-lua"));
    write(&modules, "clock.rhai", &rhai_text("assets-rhai"));
    home
}

fn resolution(order: ResolutionOrder, prefer: PreferredEngine) -> ResolutionConfig {
    ResolutionConfig::new(order, prefer)
}

/// The text `clock` renders when found for `selection` under `resolution`.
fn clock_text(
    home: &TestHome,
    selection: &EngineSelection,
    resolution: ResolutionConfig,
) -> String {
    let name = ModuleName::new("clock");
    let mut module = BuiltinModules::find_module_resolved(
        &name,
        selection,
        (
            &home.assets_env(),
            &resolution,
            std::sync::Arc::new(cranky_store::adapters::MemoryStore::default()),
        ),
    )
    .unwrap();
    module
        .init_in_main_bar(
            &ModuleConfig::new(name, ModuleOptions::default()),
            &cranky_config::domain::Config::default(),
        )
        .unwrap();
    let node = module.render_on(&MonitorId::new("DP-1"));
    let cranky_render::vdom::domain::VNodeKind::Text { text } = node.kind() else {
        panic!("expected a text node, got {:?}", node.kind());
    };
    text.as_str().to_owned()
}

#[test]
fn test_layer_first_takes_the_users_rhai_over_the_assets_lua() {
    let home = home_with_copies("resolution-layer-lua");
    let layer_first = resolution(ResolutionOrder::LayerFirst, PreferredEngine::Lua);

    assert_eq!(
        clock_text(&home, &EngineSelection::Auto, layer_first),
        "user-rhai"
    );
}

#[test]
fn test_engine_first_takes_the_preferred_engine_in_any_place_before_the_other() {
    let home = home_with_copies("resolution-engine-lua");
    let lua = resolution(ResolutionOrder::EngineFirst, PreferredEngine::Lua);
    let rhai = resolution(ResolutionOrder::EngineFirst, PreferredEngine::Rhai);

    assert_eq!(clock_text(&home, &EngineSelection::Auto, lua), "assets-lua");
    assert_eq!(clock_text(&home, &EngineSelection::Auto, rhai), "user-rhai");
}

#[test]
fn test_layer_first_prefers_the_preferred_engine_within_a_place() {
    let home = home_with_copies("resolution-layer-rhai");
    fs::remove_file(home.config_dir().as_path().join("modules/clock.rhai")).unwrap();
    let lua = resolution(ResolutionOrder::LayerFirst, PreferredEngine::Lua);
    let rhai = resolution(ResolutionOrder::LayerFirst, PreferredEngine::Rhai);

    assert_eq!(clock_text(&home, &EngineSelection::Auto, lua), "assets-lua");
    assert_eq!(
        clock_text(&home, &EngineSelection::Auto, rhai),
        "assets-rhai"
    );
}

#[test]
fn test_a_pinned_engine_wins_over_both_keys() {
    let home = home_with_copies("resolution-pinned");
    let lua = EngineSelection::Explicit(EngineId::new("lua"));

    for order in [ResolutionOrder::LayerFirst, ResolutionOrder::EngineFirst] {
        for prefer in [PreferredEngine::Lua, PreferredEngine::Rhai] {
            assert_eq!(
                clock_text(&home, &lua, resolution(order, prefer)),
                "assets-lua",
                "{order:?} {prefer:?}"
            );
        }
    }
}

#[test]
fn test_the_extensions_follow_the_preference_and_the_pin() {
    let auto = EngineSelection::Auto;
    let rhai = EngineSelection::Explicit(EngineId::new("rhai"));

    assert_eq!(
        BuiltinModules::extensions_for(&auto, PreferredEngine::Rhai),
        ["rhai", "lua"]
    );
    assert_eq!(
        BuiltinModules::extensions_for(&rhai, PreferredEngine::Lua),
        ["rhai"]
    );
}

/// A home whose user directory has a module `probe` in both engines, rendering what the
/// function of its `options` library says, and a user `options` library of its own.
fn home_with_a_user_library(label: &str) -> TestHome {
    let home = TestHome::new(label);
    let libraries = home.config_dir().lib_dir();
    let modules = home.config_dir().modules_dir();
    let lua_library = r#"return { rejected = function() return "mine" end }"#;
    let lua_probe = r#"local options = require("options")
function render(monitor) return ui.text(options.rejected()) end"#;
    let rhai_probe = r#"import "options" as options;
fn render(monitor) { ui.text(options::rejected()) }"#;
    write(&libraries, "options.lua", lua_library);
    write(&libraries, "options.rhai", r#"fn rejected() { "mine" }"#);
    write(&modules, "probe.lua", lua_probe);
    write(&modules, "probe.rhai", rhai_probe);
    home
}

/// What `probe` renders when pinned to `engine`.
fn probe_text(home: &TestHome, engine: &str) -> String {
    let name = ModuleName::new("probe");
    let pin = EngineSelection::Explicit(EngineId::new(engine));
    let mut module = BuiltinModules::find_module(&name, &pin, &home.env()).unwrap();
    let config = ModuleConfig::new(name, ModuleOptions::default());
    module
        .init_in_main_bar(&config, &cranky_config::domain::Config::default())
        .unwrap();
    let node = module.render_on(&MonitorId::new("DP-1"));
    let cranky_render::vdom::domain::VNodeKind::Text { text } = node.kind() else {
        panic!("expected a text node, got {:?}", node.kind());
    };
    text.as_str().to_owned()
}

#[test]
fn test_a_users_library_replaces_the_builtin_one_in_each_engine() {
    let home = home_with_a_user_library("resolution-library");

    for engine in ["lua", "rhai"] {
        assert_eq!(probe_text(&home, engine), "mine", "{engine}");
    }
}

#[test]
fn test_the_builtin_options_library_writes_the_same_warning_in_both_engines() {
    let home = TestHome::new("resolution-options-library");
    let modules = home.config_dir().modules_dir();
    let lua_probe = r#"local options = require("options")
function render(monitor)
    return ui.text(options.rejected("volume", "step", 0, "a number from 1 to 100", 5))
end"#;
    let rhai_probe = r#"import "options" as options;
fn render(monitor) { ui.text(options::rejected("volume", "step", 0, "a number from 1 to 100", 5)) }"#;
    write(&modules, "probe.lua", lua_probe);
    write(&modules, "probe.rhai", rhai_probe);
    let expected = "volume: option step = 0 is not a number from 1 to 100; keeping 5";

    for engine in ["lua", "rhai"] {
        assert_eq!(probe_text(&home, engine), expected, "{engine}");
    }
}
