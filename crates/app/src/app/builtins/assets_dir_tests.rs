//! Tests of the module lookup and watch with an assets directory: user dir, then assets dir,
//! then the binary.

use super::tests::collect_texts;
use super::*;
use cranky_config::domain::{EngineId, EngineSelection};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::ModuleName;
use cranky_test_utils::TestHome;
use std::fs;

fn write(dir: &Path, file: &str, source: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(file), source).unwrap();
}

fn user_dir(home: &TestHome) -> std::path::PathBuf {
    home.config_dir().as_path().join("modules")
}

fn modules_dir(home: &TestHome) -> std::path::PathBuf {
    home.assets_path().join("modules")
}

fn lua_text(text: &str) -> String {
    format!("function render(monitor) return ui.text(\"{text}\") end")
}

fn rhai_text(text: &str) -> String {
    format!("fn render(monitor) {{ ui.text(\"{text}\") }}")
}

/// The text the module `clock` renders, as found for `selection` in `home`'s assets environment.
fn clock_text(home: &TestHome, selection: &EngineSelection) -> String {
    let name = ModuleName::new("clock");
    let mut module =
        BuiltinModules::find_module(&name, selection, home.assets_env().as_ref()).unwrap();
    module
        .init_in_main_bar(
            &cranky_config::domain::ModuleConfig::new(
                name,
                cranky_primitives::ModuleOptions::default(),
            ),
            &cranky_config::domain::Config::default(),
        )
        .unwrap();
    let node = module.render_on(&cranky_primitives::MonitorId::new("DP-1"));
    let cranky_render::vdom::domain::VNodeKind::Text { text } = node.kind() else {
        panic!("expected a text node, got {:?}", node.kind());
    };
    text.as_str().to_owned()
}

#[test]
fn test_a_module_comes_from_the_user_then_the_assets_dir_then_the_binary() {
    let home = TestHome::new("builtins-assets-order");
    let auto = EngineSelection::Auto;
    write(&modules_dir(&home), "clock.lua", &lua_text("assets"));
    assert_eq!(clock_text(&home, &auto), "assets");

    write(&user_dir(&home), "clock.lua", &lua_text("user"));
    assert_eq!(clock_text(&home, &auto), "user");
}

#[test]
fn test_a_module_missing_from_the_assets_dir_falls_back_to_the_embedded_one() {
    let home = TestHome::new("builtins-assets-fallback");
    write(&modules_dir(&home), "other.lua", &lua_text("other"));
    let name = ModuleName::new("clock");
    let embedded =
        BuiltinModules::find_module(&name, &EngineSelection::Auto, home.env().as_ref()).unwrap();
    let from_assets_env =
        BuiltinModules::find_module(&name, &EngineSelection::Auto, home.assets_env().as_ref())
            .unwrap();
    let monitor = cranky_primitives::MonitorId::new("DP-1");

    assert_eq!(
        from_assets_env.render_on(&monitor).kind(),
        embedded.render_on(&monitor).kind()
    );
}

/// The assets directory beats the binary for every engine before the binary is tried: an
/// assets Rhai clock wins over the embedded Lua one, as a user one does.
#[test]
fn test_an_assets_script_of_any_engine_beats_the_embedded_builtin() {
    let home = TestHome::new("builtins-assets-engine");
    write(&modules_dir(&home), "clock.rhai", &rhai_text("assets rhai"));

    assert_eq!(clock_text(&home, &EngineSelection::Auto), "assets rhai");
}

#[test]
fn test_a_user_script_of_any_engine_beats_an_assets_script() {
    let home = TestHome::new("builtins-assets-user-engine");
    write(&modules_dir(&home), "clock.lua", &lua_text("assets lua"));
    write(&user_dir(&home), "clock.rhai", &rhai_text("user rhai"));

    assert_eq!(clock_text(&home, &EngineSelection::Auto), "user rhai");
}

#[test]
fn test_an_explicit_engine_ignores_the_assets_script_of_the_other_one() {
    let home = TestHome::new("builtins-assets-explicit");
    write(&modules_dir(&home), "clock.lua", &lua_text("assets lua"));
    write(&modules_dir(&home), "clock.rhai", &rhai_text("assets rhai"));

    let rhai = EngineSelection::Explicit(EngineId::new("rhai"));
    assert_eq!(clock_text(&home, &rhai), "assets rhai");
}

/// A script in the assets directory that does not load is skipped for the binary's copy.
#[test]
fn test_a_broken_assets_script_falls_through_to_the_embedded_one() {
    let home = TestHome::new("builtins-assets-broken");
    write(&modules_dir(&home), "clock.rhai", "fn render(monitor) {");

    let rhai = EngineSelection::Explicit(EngineId::new("rhai"));
    let module =
        BuiltinModules::find_module(&ModuleName::new("clock"), &rhai, home.assets_env().as_ref())
            .unwrap();

    let embedded =
        BuiltinModules::find_module(&ModuleName::new("clock"), &rhai, home.env().as_ref()).unwrap();
    let monitor = cranky_primitives::MonitorId::new("DP-1");
    let drawn = |module: &dyn AnyModulePort| {
        let mut texts = Vec::new();
        collect_texts(&module.render_on(&monitor), &mut texts);
        texts
    };
    let shown = drawn(embedded.as_ref());
    assert!(!shown.is_empty(), "the embedded clock draws its texts");
    assert_eq!(drawn(module.as_ref()), shown);
}

#[test]
fn test_without_an_assets_dir_the_assets_folder_is_not_read() {
    let home = TestHome::new("builtins-assets-unset");
    write(&modules_dir(&home), "mine.lua", &lua_text("assets"));
    let name = ModuleName::new("mine");

    let without = BuiltinModules::find_module(&name, &EngineSelection::Auto, home.env().as_ref());
    let with =
        BuiltinModules::find_module(&name, &EngineSelection::Auto, home.assets_env().as_ref());

    assert!(matches!(without, Err(BuiltinError::ModuleNotFound { .. })));
    assert!(with.is_ok());
}

/// Every module the commands asked to reload until none arrives for two seconds.
fn reloads(rx: &std::sync::mpsc::Receiver<crate::app::commands::SystemCommand>) -> Vec<String> {
    let mut names = Vec::new();
    while let Ok(command) = rx.recv_timeout(std::time::Duration::from_secs(2)) {
        let crate::app::commands::SystemCommand::ReloadModule(name) = command else {
            panic!("expected a module reload, got {command:?}");
        };
        names.push(name.as_str().to_owned());
    }
    names
}

fn watch(
    home: &TestHome,
) -> (
    Box<dyn notify::Watcher>,
    std::sync::mpsc::Receiver<crate::app::commands::SystemCommand>,
) {
    let (tx, rx) = std::sync::mpsc::channel();
    let sender = move |command: crate::app::commands::SystemCommand| {
        let _ = tx.send(command);
    };
    let watcher =
        BuiltinModules::watch_scripts(std::sync::Arc::new(sender), home.assets_env().as_ref())
            .unwrap();
    (watcher, rx)
}

#[test]
fn test_watching_reloads_a_script_modified_in_the_assets_dir() {
    let home = TestHome::new("builtins-assets-watch");
    write(&modules_dir(&home), "mine.lua", &lua_text("before"));
    let (_watcher, rx) = watch(&home);

    write(&modules_dir(&home), "mine.lua", &lua_text("after"));

    let names = reloads(&rx);
    assert!(names.contains(&"mine".to_owned()), "{names:?}");
}

#[test]
fn test_watching_reloads_the_user_directory_and_the_assets_dir_together() {
    let home = TestHome::new("builtins-assets-watch-both");
    write(&modules_dir(&home), "theirs.lua", &lua_text("before"));
    write(&user_dir(&home), "mine.lua", &lua_text("before"));
    let (_watcher, rx) = watch(&home);

    write(&user_dir(&home), "mine.lua", &lua_text("after"));
    write(&modules_dir(&home), "theirs.lua", &lua_text("after"));

    let names = reloads(&rx);
    assert!(names.contains(&"mine".to_owned()), "{names:?}");
    assert!(names.contains(&"theirs".to_owned()), "{names:?}");
}

#[test]
fn test_watching_starts_when_the_assets_dir_has_no_module_folder() {
    let home = TestHome::new("builtins-assets-watch-empty");
    fs::create_dir_all(home.assets_path()).unwrap();
    // `watch` fails the test when `watch_scripts` returns an error.
    let _started = watch(&home);
}
