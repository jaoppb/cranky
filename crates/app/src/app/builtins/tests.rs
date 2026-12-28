//! Tests of the built-in modules: lookup and reload, with every script behaviour checked
//! against both the Lua and the Rhai builtins.

use super::*;
use cranky_config::domain::{Config, EngineId, EngineSelection, ModuleConfig};
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{ModuleOptions, MonitorId};
use cranky_render::vdom::domain::VNode;
use cranky_test_utils::TestHome;
use std::fs;

pub(super) fn get_test_env() -> cranky_test_utils::TestHome {
    cranky_test_utils::TestHome::new("builtins")
}

/// The built-in `name` that `find_module` finds for the engine `engine`.
pub(super) fn find_builtin(env: &TestHome, name: &str, engine: &str) -> Box<dyn AnyModulePort> {
    let selection = EngineSelection::Explicit(EngineId::new(engine));
    BuiltinModules::find_module(&cranky_primitives::ModuleName::new(name), &selection, env)
        .unwrap_or_else(|_| panic!("Failed to find {name} for {engine}"))
}

/// The built-in `name` for the engine `engine`, initialised with `options`, pinned to that
/// engine, under the default configuration.
pub(super) fn init_builtin(
    env: &TestHome,
    (name, engine): (&str, &str),
    options: ModuleOptions,
) -> Box<dyn AnyModulePort> {
    let mut module = find_builtin(env, name, engine);
    let config = ModuleConfig::new(cranky_primitives::ModuleName::new(name), options)
        .with_engine(EngineSelection::Explicit(EngineId::new(engine)));
    module
        .init_in_main_bar(&config, &Config::default())
        .unwrap();
    module
}

/// Refreshes the time signal of `module` from a hub whose time is `unix_seconds`, in UTC.
pub(super) fn refresh_time(module: &mut dyn AnyModulePort, unix_seconds: i64) {
    let hub = SignalHub::new(Config::default());
    hub.time_tx()
        .send(cranky_time::LocalTime::utc(unix_seconds))
        .unwrap();
    module.refresh(&hub, &[SignalKind::Time]);
}

/// What `module` renders on the monitor `monitor`.
pub(super) fn render_on(module: &dyn AnyModulePort, monitor: &str) -> VNode {
    module.render_on(&MonitorId::new(monitor))
}

/// Every builtin module loads from an empty home in both engines, and loading creates nothing
/// under it.
#[test]
fn test_every_builtin_module_loads_from_an_empty_home_without_writing_to_it() {
    let home = get_test_env();
    for file_name in cranky_embedded::modules::file_names() {
        let (name, engine) = file_name
            .split_once('.')
            .expect("a file name with an extension");
        find_builtin(&home, name, engine);
    }
    assert!(home.is_empty());
}

/// The class and source of every image of the tree under `node`, in order.
pub(super) fn collect_images(
    node: &cranky_render::vdom::domain::VNode,
    images: &mut Vec<(String, String)>,
) {
    if let cranky_render::vdom::domain::VNodeKind::Image { src: Some(src), .. } = node.kind() {
        let classes = format!("{:?}", node.class_names());
        let class = if classes.contains("app-icon") {
            "app-icon"
        } else {
            "picture"
        };
        images.push((class.to_owned(), src.as_str().to_owned()));
    }
    for child in node.children() {
        collect_images(child, images);
    }
}

pub(super) fn collect_texts(node: &cranky_render::vdom::domain::VNode, texts: &mut Vec<String>) {
    if let cranky_render::vdom::domain::VNodeKind::Text { text } = node.kind() {
        texts.push(text.as_str().to_string());
    }
    for child in node.children() {
        collect_texts(child, texts);
    }
}

#[test]
fn test_find_module_unsupported_engine() {
    use cranky_primitives::ModuleName;
    let env = get_test_env();
    let selection = EngineSelection::Explicit(EngineId::new("python"));
    let err = BuiltinModules::find_module(&ModuleName::new("clock"), &selection, &env)
        .err()
        .expect("Expected error");
    assert_eq!(
        err,
        BuiltinError::UnsupportedEngine {
            engine: "python".to_string(),
            module_name: ModuleName::new("clock"),
        }
    );
}

#[test]
fn test_find_module_not_found() {
    use cranky_primitives::ModuleName;
    let env = get_test_env();
    let err = BuiltinModules::find_module(
        &ModuleName::new("nonexistent_module_test"),
        &EngineSelection::Auto,
        &env,
    )
    .err()
    .expect("Expected error");
    assert_eq!(
        err,
        BuiltinError::ModuleNotFound {
            module_name: ModuleName::new("nonexistent_module_test"),
            engine_suffix: String::new(),
        }
    );
}

#[test]
fn test_find_module_not_found_with_engine() {
    use cranky_primitives::ModuleName;
    let env = get_test_env();
    let selection = EngineSelection::Explicit(EngineId::new("rhai"));
    let err = BuiltinModules::find_module(
        &ModuleName::new("nonexistent_module_test"),
        &selection,
        &env,
    )
    .err()
    .expect("Expected error");
    assert_eq!(
        err,
        BuiltinError::ModuleNotFound {
            module_name: ModuleName::new("nonexistent_module_test"),
            engine_suffix: " (engine: rhai)".to_string(),
        }
    );
}

#[test]
fn test_builtin_error_display() {
    use cranky_primitives::ModuleName;
    assert_eq!(
        ScriptWatchError("denied".into()).to_string(),
        "Failed to create watcher: denied"
    );
    assert_eq!(
        BuiltinError::UnsupportedEngine {
            engine: "py".into(),
            module_name: ModuleName::new("mod"),
        }
        .to_string(),
        "Unsupported engine 'py' for module 'mod' (expected 'rhai' or 'lua')"
    );
    assert_eq!(
        BuiltinError::ModuleNotFound {
            module_name: ModuleName::new("mod"),
            engine_suffix: " (engine: rhai)".to_string(),
        }
        .to_string(),
        "Module 'mod' not found (engine: rhai)"
    );
}

/// Writes `source` as the module script `file` in the user module directory of `home`.
fn write_user_module(home: &cranky_test_utils::TestHome, file: &str, source: &str) {
    let dir = home.config_dir().as_path().join("modules");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(file), source).unwrap();
}

/// A Lua module script that renders `text`.
fn lua_text_module(text: &str) -> String {
    format!("function render(monitor) return ui.text(\"{text}\") end")
}

/// A Rhai module script that renders `text`.
fn rhai_text_module(text: &str) -> String {
    format!("fn render(monitor) {{ ui.text(\"{text}\") }}")
}

/// The text rendered on DP-1 by the module `name` that `find_module` picks for `selection`.
fn found_text(
    home: &cranky_test_utils::TestHome,
    name: &str,
    selection: &EngineSelection,
) -> String {
    use cranky_primitives::ModuleName;
    let mut module = BuiltinModules::find_module(&ModuleName::new(name), selection, home)
        .unwrap_or_else(|error| panic!("{name}: {error}"));
    module
        .init_in_main_bar(
            &cranky_config::domain::ModuleConfig::new(
                ModuleName::new(name),
                cranky_primitives::ModuleOptions::default(),
            ),
            &cranky_config::domain::Config::default(),
        )
        .unwrap();
    let node = module.render_on(&cranky_primitives::MonitorId::new("DP-1"));
    let cranky_render::vdom::domain::VNodeKind::Text { text } = node.kind() else {
        panic!("{name}: expected a text node, got {:?}", node.kind());
    };
    text.as_str().to_string()
}

#[test]
fn test_find_module_auto_order_is_lua_then_rhai() {
    let home = get_test_env();
    write_user_module(&home, "pick.lua", &lua_text_module("lua"));
    write_user_module(&home, "pick.rhai", &rhai_text_module("rhai"));

    assert_eq!(found_text(&home, "pick", &EngineSelection::Auto), "lua");
}

#[test]
fn test_find_module_explicit_lua_skips_the_rhai_script() {
    let home = get_test_env();
    write_user_module(&home, "pick.lua", &lua_text_module("lua"));
    write_user_module(&home, "pick.rhai", &rhai_text_module("rhai"));

    let lua = EngineSelection::Explicit(EngineId::new("lua"));
    assert_eq!(found_text(&home, "pick", &lua), "lua");
}

#[test]
fn test_find_module_explicit_engine_skips_the_other_engine() {
    let home = get_test_env();
    write_user_module(&home, "pick.lua", &lua_text_module("lua"));
    write_user_module(&home, "pick.rhai", &rhai_text_module("rhai"));

    let rhai = EngineSelection::Explicit(EngineId::new("rhai"));
    assert_eq!(found_text(&home, "pick", &rhai), "rhai");
}

/// The user directory is searched with every engine before the embedded builtins: a user
/// Rhai clock wins over the embedded Lua one even though Lua comes first.
#[test]
fn test_find_module_user_script_of_any_engine_beats_an_embedded_builtin() {
    let home = get_test_env();
    write_user_module(&home, "clock.rhai", &rhai_text_module("user clock"));

    assert_eq!(
        found_text(&home, "clock", &EngineSelection::Auto),
        "user clock"
    );
}

/// A script that fails to load is skipped for the next candidate. Rhai compiles when the
/// module loads (a Lua chunk only runs at `init`, so a broken Lua script is still found).
#[test]
fn test_find_module_falls_through_a_script_that_fails_to_load() {
    let home = get_test_env();
    write_user_module(&home, "clock.rhai", "fn render(monitor) {");

    let found = find_builtin(&home, "clock", "rhai");

    let node = render_on(found.as_ref(), "DP-1");
    assert_eq!(
        node.class_names(),
        render_of_the_embedded_clock().class_names()
    );
    assert_ne!(node.children(), []);
}

/// What the built-in Rhai clock renders.
fn render_of_the_embedded_clock() -> VNode {
    let home = get_test_env();
    let clock = find_builtin(&home, "clock", "rhai");
    render_on(clock.as_ref(), "DP-1")
}

/// Starts watching the module directories of `home`, returning the watcher and the commands
/// it sends.
fn watch(
    home: &cranky_test_utils::TestHome,
) -> (
    Box<dyn notify::Watcher>,
    std::sync::mpsc::Receiver<crate::app::commands::SystemCommand>,
) {
    let (tx, rx) = std::sync::mpsc::channel();
    let sender = move |command: crate::app::commands::SystemCommand| {
        let _ = tx.send(command);
    };
    let watcher = BuiltinModules::watch_scripts(std::sync::Arc::new(sender), home).unwrap();
    (watcher, rx)
}

/// Every module asked to reload until no command arrives for two seconds, in order.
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

#[test]
fn test_watching_reloads_a_script_modified_in_the_user_module_directory() {
    let home = get_test_env();
    write_user_module(&home, "mine.lua", &lua_text_module("before"));
    let (_watcher, rx) = watch(&home);

    write_user_module(&home, "mine.lua", &lua_text_module("after"));

    let names = reloads(&rx);
    assert!(names.contains(&"mine".to_owned()), "{names:?}");
}

#[test]
fn test_watching_ignores_removals_and_creations() {
    let home = get_test_env();
    write_user_module(&home, "gone.lua", &lua_text_module("gone"));
    let user = home.config_dir().as_path().join("modules");
    let (_watcher, rx) = watch(&home);

    fs::remove_file(user.join("gone.lua")).unwrap();
    // Created but never written: a create event, no modification.
    fs::File::create(user.join("touched.lua")).unwrap();
    write_user_module(&home, "kept.lua", &lua_text_module("kept"));

    let names = reloads(&rx);
    assert!(names.iter().all(|name| name == "kept"), "{names:?}");
    assert_ne!(names, Vec::<String>::new());
}

/// A modified script is logged at debug level under the `cranky::app::builtins` target, then
/// reloaded under its file stem.
#[test]
fn test_a_modified_script_is_logged_under_the_builtins_target() {
    let (tx, rx) = std::sync::mpsc::channel();
    let sender = move |command: crate::app::commands::SystemCommand| {
        let _ = tx.send(command);
    };

    let logs = cranky_test_utils::capture_logs(|| {
        reload_script(Path::new("/modules/clock.lua"), &sender);
    });

    assert_eq!(
        logs,
        "DEBUG cranky::app::builtins: Script modified: \"/modules/clock.lua\"\n"
    );
    assert_eq!(
        rx.try_recv().unwrap(),
        crate::app::commands::SystemCommand::ReloadModule("clock".into())
    );
}

#[test]
fn test_watching_starts_even_when_no_module_directory_exists() {
    let home = get_test_env();
    // `watch` fails the test when `watch_scripts` returns an error.
    let _started = watch(&home);
}

#[test]
fn test_a_user_module_in_the_resolved_config_dir_overrides_the_builtin() {
    let home = TestHome::with_config_dir("builtins-xdg-override", "elsewhere/cranky");
    write_user_module(&home, "clock.lua", &lua_text_module("moved"));

    assert_eq!(found_text(&home, "clock", &EngineSelection::Auto), "moved");
}

#[test]
fn test_watching_follows_the_resolved_config_dir() {
    let home = TestHome::with_config_dir("builtins-xdg-watch", "elsewhere/cranky");
    write_user_module(&home, "mine.lua", &lua_text_module("before"));
    let (_watcher, rx) = watch(&home);

    write_user_module(&home, "mine.lua", &lua_text_module("after"));

    let names = reloads(&rx);
    assert!(names.contains(&"mine".to_owned()), "{names:?}");
}

#[test]
fn test_the_automatic_extensions_are_lua_then_rhai() {
    assert_eq!(
        BuiltinModules::extensions_for(&EngineSelection::Auto, PreferredEngine::Lua),
        ["lua", "rhai"]
    );
}

/// A user module directory created after the watch started is watched: a script written into it
/// reloads, with no restart.
#[test]
fn test_watching_reloads_a_script_in_a_user_directory_created_after_start() {
    let home = cranky_test_utils::TestHome::new("builtins-late-watch");
    let modules = home.config_dir().as_path().join("modules");
    let (tx, rx) = std::sync::mpsc::channel();
    let sender = move |command: crate::app::commands::SystemCommand| {
        let _ = tx.send(command);
    };
    let watcher = BuiltinModules::late_script_watcher(std::sync::Arc::new(sender), &home).unwrap();

    // The watcher settles once every directory it was asked for exists.
    std::fs::create_dir_all(&modules).unwrap();
    std::fs::create_dir_all(home.config_dir().lib_dir()).unwrap();
    assert!(watcher.wait_settled(std::time::Duration::from_secs(30)));
    write_user_module(&home, "mine.lua", "-- written");

    let command = rx.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    assert_eq!(
        command,
        crate::app::commands::SystemCommand::ReloadModule("mine".into())
    );
}

/// The module `note` of `engine`, a user script holding `script`, as it renders.
fn scripted_tree((script, engine): (&str, &str)) -> VNode {
    let home = get_test_env();
    write_user_module(&home, &format!("note.{engine}"), script);
    let selection = EngineSelection::Explicit(EngineId::new(engine));
    let name = cranky_primitives::ModuleName::new("note");
    let mut module = BuiltinModules::find_module(&name, &selection, &home).unwrap();
    let config = ModuleConfig::new(name, ModuleOptions::default());
    module
        .init_in_main_bar(&config, &Config::default())
        .unwrap();
    render_on(module.as_ref(), "DP-1")
}

/// The height of `tree`, its texts styled by `css`, laid out with no axis pinned.
fn laid_out_height(tree: &VNode, css: &str) -> u32 {
    use cranky_render::layout_engine::ports::LayoutEnginePort;
    use cranky_render::styling::ports::CssParserPort;
    let sheet = cranky_render::styling::adapters::lightningcss::LightningCssAdapter::new()
        .parse_stylesheet(
            cranky_render::styling::domain::StyleSheetName::new("note").unwrap(),
            css,
        )
        .unwrap();
    let resolver =
        cranky_render::styling::adapters::fs_loader::CompositeStyleResolver::new(vec![sheet]);
    let main = cranky_primitives::BarVariant::of_bar(cranky_primitives::BarName::main());
    let pass = cranky_render::vdom::domain::styling_bridge::StylePass::new(&resolver, &main);
    let root = cranky_render::layout_engine::domain::LayoutRoot::new(
        tree.resolve_styles(&pass),
        cranky_primitives::geometry::Position::new(0, 0),
        cranky_primitives::SizeConstraint::none(),
    );
    cranky_render::layout_engine::adapters::taffy::TaffyLayoutAdapter::new()
        .calculate_layout(root, &mut TenPerChar)
        .unwrap()
        .rect()
        .size()
        .height()
}

/// Ten pixels a character and twenty a line, broken at any character.
struct TenPerChar;

impl cranky_canvas::ports::text::TextMeasurer for TenPerChar {
    fn measure(
        &mut self,
        text: &str,
        _font: cranky_canvas::ports::text::TextFont<'_>,
    ) -> cranky_primitives::geometry::Size {
        let width = u32::try_from(text.len()).unwrap().saturating_mul(10);
        cranky_primitives::geometry::Size::new(width, 20)
    }

    fn measure_wrapped(
        &mut self,
        text: cranky_canvas::ports::text::WrappedText<'_>,
        width: Option<u32>,
    ) -> cranky_primitives::geometry::Size {
        let length = u32::try_from(text.text().len()).unwrap().saturating_mul(10);
        let width = width.map_or(length, |width| width.min(length)).max(10);
        let mut lines = length.div_ceil(width);
        if let cranky_canvas::ports::text::LineLimit::Lines(most) = text.limit() {
            lines = lines.min(u32::try_from(most.get()).unwrap());
        }
        cranky_primitives::geometry::Size::new(width, lines.saturating_mul(20))
    }
}

#[test]
fn a_wrapping_text_takes_the_same_room_from_lua_and_rhai() {
    let lua = r#"function render(monitor)
        local body = ui.text({ class = "body", text = "abcdefghijklmnopqrstuvwxyzabcd" })
        return ui.flex({ class = "root", children = { body } })
    end"#;
    let rhai = r#"fn render(monitor) {
        let body = ui.text(#{ class: "body", text: "abcdefghijklmnopqrstuvwxyzabcd" });
        ui.flex(#{ class: "root", children: [body] })
    }"#;
    let wrapping = ".root { width: 100px; flex-direction: column; white-space: pre-wrap; }";

    for module in [(lua, "lua"), (rhai, "rhai")] {
        let tree = scripted_tree(module);
        assert_eq!(laid_out_height(&tree, wrapping), 60, "{}", module.1);
        let clamped = format!("{wrapping} .body {{ line-clamp: 2; }}");
        assert_eq!(laid_out_height(&tree, &clamped), 40, "{}", module.1);
        assert_eq!(laid_out_height(&tree, ".root { width: 100px; }"), 20);
    }
}
