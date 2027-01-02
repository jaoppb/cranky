//! `require` in Lua and `import` in Rhai load cranky libraries the same way.
use crate::adapters::{LuaEngineAdapter, RhaiEngineAdapter};
use crate::ports::{LibrarySourcePort, ModuleError, ScriptEnginePort};
use cranky_config::domain::{Config, ModuleConfig};
use cranky_module_runtime::ports::{
    AnyModulePort, BarView, DeprecatedName, ModuleInitError, RenderContext,
};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{ModuleOptions, MonitorId};
use cranky_render::vdom::domain::VNodeKind;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The libraries of a test, by name and extension.
struct Fake(BTreeMap<(&'static str, &'static str), &'static str>);

impl LibrarySourcePort for Fake {
    fn library(&self, name: &str, extension: &str) -> Option<String> {
        self.0
            .iter()
            .find(|((known, kind), _)| *known == name && *kind == extension)
            .map(|(_, source)| (*source).to_string())
    }
}

/// The two engines, each with the libraries `files`, and the script of each.
fn engines(
    files: &[((&'static str, &'static str), &'static str)],
    lua: &'static str,
    rhai: &'static str,
) -> [(Box<dyn ScriptEnginePort>, &'static str); 2] {
    let fake = Arc::new(Fake(files.iter().copied().collect()));
    [
        (
            Box::new(LuaEngineAdapter::new(
                fake.clone(),
                std::sync::Arc::new(cranky_store::adapters::MemoryStore::default()),
            )),
            lua,
        ),
        (
            Box::new(RhaiEngineAdapter::new(
                fake,
                std::sync::Arc::new(cranky_store::adapters::MemoryStore::default()),
            )),
            rhai,
        ),
    ]
}

/// Loads and initializes `source`, returning the module or the error of either step.
fn started(engine: &dyn ScriptEnginePort, source: &str) -> Result<Box<dyn AnyModulePort>, String> {
    let mut module = engine
        .load_module("probe", source)
        .map_err(|ModuleError::Internal { message }| message)?;
    let config = ModuleConfig::new("probe".into(), ModuleOptions::default());
    module
        .init_in_main_bar(&config, &Config::default())
        .map_err(|error: ModuleInitError| error.to_string())?;
    Ok(module)
}

/// What `render` shows.
fn shown(module: &dyn AnyModulePort) -> String {
    let node = module.render_on(&MonitorId::new("DP-1"));
    let VNodeKind::Text { text } = node.kind() else {
        panic!("Expected a text node");
    };
    text.as_str().to_string()
}

const LUA_GREET: &str = r#"
local greet = require("greet")
function render(monitor) return ui.text({ text = greet.hello("bar") }) end
"#;

const RHAI_GREET: &str = r#"
import "greet" as greet;
fn render(monitor) { ui.text(#{ text: greet::hello("bar") }) }
"#;

#[test]
fn test_a_script_uses_the_functions_of_a_library_on_every_render_in_both_engines() {
    let files = [
        (
            ("greet", "lua"),
            r#"return { hello = function(who) return "hello " .. who end }"#,
        ),
        (("greet", "rhai"), r#"fn hello(who) { "hello " + who }"#),
    ];
    for (engine, script) in engines(&files, LUA_GREET, RHAI_GREET) {
        let module = started(engine.as_ref(), script).unwrap();
        assert_eq!(shown(module.as_ref()), "hello bar");
        assert_eq!(shown(module.as_ref()), "hello bar");
        assert_eq!(module.library_record().names(), ["greet"]);
    }
}

#[test]
fn test_a_library_imports_another_one_and_both_are_recorded_in_both_engines() {
    let files = [
        (
            ("greet", "lua"),
            r#"local word = require("word")
return { hello = function(who) return word.text() .. " " .. who end }"#,
        ),
        (
            ("word", "lua"),
            r#"return { text = function() return "hi" end }"#,
        ),
        (
            ("greet", "rhai"),
            r#"import "word" as word;
fn hello(who) { word::text() + " " + who }"#,
        ),
        (("word", "rhai"), r#"fn text() { "hi" }"#),
    ];
    for (engine, script) in engines(&files, LUA_GREET, RHAI_GREET) {
        let module = started(engine.as_ref(), script).unwrap();
        assert_eq!(shown(module.as_ref()), "hi bar");
        assert_eq!(module.library_record().names(), ["greet", "word"]);
    }
}

#[test]
fn test_a_library_no_place_has_fails_the_module_naming_it_in_both_engines() {
    for (engine, script) in engines(&[], LUA_GREET, RHAI_GREET) {
        let Err(message) = started(engine.as_ref(), script) else {
            panic!("a missing library loaded");
        };
        assert!(message.contains("greet"), "{message}");
    }
}

#[test]
fn test_a_missing_library_is_still_recorded_so_that_creating_it_reloads_the_module() {
    let lua = LuaEngineAdapter::default();
    let mut module = lua.load_module("probe", LUA_GREET).unwrap();
    let config = ModuleConfig::new("probe".into(), ModuleOptions::default());

    assert!(
        module
            .init_in_main_bar(&config, &Config::default())
            .is_err()
    );

    assert_eq!(module.library_record().names(), ["greet"]);
}

#[test]
fn test_a_library_is_only_found_with_the_engines_own_extension() {
    let lua_only = [(("greet", "lua"), "return {}")];
    let rhai_only = [(("greet", "rhai"), "fn hello(who) { who }")];
    let [_, (rhai, script)] = engines(&lua_only, LUA_GREET, RHAI_GREET);
    assert!(started(rhai.as_ref(), script).is_err());
    let [(lua, script), _] = engines(&rhai_only, LUA_GREET, RHAI_GREET);
    assert!(started(lua.as_ref(), script).is_err());
}

#[test]
fn test_libraries_that_import_each_other_fail_instead_of_overflowing_in_rhai() {
    let files = [
        (
            ("greet", "rhai"),
            r#"import "word" as word; fn hello(who) { who }"#,
        ),
        (("word", "rhai"), r#"import "greet" as greet;"#),
    ];
    let [_, (rhai, script)] = engines(&files, LUA_GREET, RHAI_GREET);

    let Err(message) = started(rhai.as_ref(), script) else {
        panic!("a circle of libraries loaded");
    };

    assert!(message.contains("imports itself"), "{message}");
}

#[test]
fn test_default_engines_load_a_script_without_imports() {
    let lua = r#"function render(monitor) return ui.text({ text = "plain" }) end"#;
    let rhai = r#"fn render(monitor) { ui.text(#{ text: "plain" }) }"#;
    let engines: [(Box<dyn ScriptEnginePort>, &str); 2] = [
        (Box::new(LuaEngineAdapter::default()), lua),
        (Box::new(RhaiEngineAdapter::default()), rhai),
    ];
    for (engine, script) in engines {
        let module = started(engine.as_ref(), script).unwrap();
        assert_eq!(shown(module.as_ref()), "plain");
        assert_eq!(module.library_record().names(), Vec::<String>::new());
    }
}

const LUA_LATE: &str = r#"
function render(monitor)
    local greet = require("greet")
    return ui.text({ text = greet.hello("bar") })
end
"#;

const RHAI_LATE: &str = r#"
fn render(monitor) {
    import "greet" as greet;
    ui.text(#{ text: greet::hello("bar") })
}
"#;

#[test]
fn a_library_first_imported_after_init_joins_the_record_already_held_in_both_engines() {
    let files = [
        (
            ("greet", "lua"),
            r#"return { hello = function(who) return "hello " .. who end }"#,
        ),
        (("greet", "rhai"), r#"fn hello(who) { "hello " + who }"#),
    ];
    for (engine, script) in engines(&files, LUA_LATE, RHAI_LATE) {
        let module = started(engine.as_ref(), script).unwrap();
        let record = module.library_record();
        assert_eq!(record.names(), Vec::<String>::new());

        assert_eq!(shown(module.as_ref()), "hello bar");

        assert_eq!(record.names(), ["greet"]);
    }
}

#[test]
fn a_late_import_that_fails_is_still_recorded_in_both_engines() {
    let broken = [(("greet", "lua"), "return {"), (("greet", "rhai"), "fn (")];
    for files in [&[][..], &broken[..]] {
        for (engine, script) in engines(files, LUA_LATE, RHAI_LATE) {
            let module = started(engine.as_ref(), script).unwrap();
            let record = module.library_record();

            let monitor = MonitorId::new("DP-1");
            let rendered = module.try_render(&RenderContext::new(&monitor, &BarView::default()));

            assert!(rendered.is_err());
            assert_eq!(record.names(), ["greet"]);
        }
    }
}

/// The names of the sheets `module` is styled with, in cascade order.
fn sheets(module: &dyn AnyModulePort) -> Vec<String> {
    let names = module.style_sheets();
    names.iter().map(|name| name.as_str().to_owned()).collect()
}

/// `outer` imports `inner` and both declare sheets; `words` declares none and `other` repeats one.
const STYLED: [((&str, &str), &str); 6] = [
    (
        ("outer", "lua"),
        r#"local inner = require("inner")
return { metadata = function() return { styles = { "outer", "shared" } } end }"#,
    ),
    (
        ("inner", "lua"),
        r#"return { metadata = function() return { styles = { "inner", "shared" } } end }"#,
    ),
    (
        ("other", "lua"),
        r#"return { metadata = function() return { styles = { "inner", "other" } } end }"#,
    ),
    (
        ("outer", "rhai"),
        r#"import "inner" as inner;
fn metadata() { #{ styles: ["outer", "shared"] } }"#,
    ),
    (
        ("inner", "rhai"),
        r#"fn metadata() { #{ styles: ["inner", "shared"] } }"#,
    ),
    (
        ("other", "rhai"),
        r#"fn metadata() { #{ styles: ["inner", "other"] } }"#,
    ),
];

#[test]
fn a_module_gets_the_sheets_of_its_libraries_before_its_own_in_both_engines() {
    let lua = r#"
local outer = require("outer")
local other = require("other")
function render(monitor) return ui.text({ text = "x" }) end
"#;
    let rhai = r#"
import "outer" as outer;
import "other" as other;
fn render(monitor) { ui.text(#{ text: "x" }) }
"#;
    for (engine, script) in engines(&STYLED, lua, rhai) {
        let module = started(engine.as_ref(), script).unwrap();

        assert_eq!(
            sheets(module.as_ref()),
            ["inner", "shared", "outer", "other", "probe"]
        );
    }
}

#[test]
fn a_sheet_the_module_lists_stays_where_the_module_put_it_in_both_engines() {
    let lua = r#"
local inner = require("inner")
function metadata() return { styles = { "probe", "inner" } } end
function render(monitor) return ui.text({ text = "x" }) end
"#;
    let rhai = r#"
import "inner" as inner;
fn metadata() { #{ styles: ["probe", "inner"] } }
fn render(monitor) { ui.text(#{ text: "x" }) }
"#;
    for (engine, script) in engines(&STYLED, lua, rhai) {
        let module = started(engine.as_ref(), script).unwrap();

        assert_eq!(sheets(module.as_ref()), ["shared", "probe", "inner"]);
    }
}

#[test]
fn a_late_import_brings_its_sheets_to_the_running_module_in_both_engines() {
    let lua = r#"
function render(monitor)
    local inner = require("inner")
    return ui.text({ text = "x" })
end
"#;
    let rhai = r#"
fn render(monitor) {
    import "inner" as inner;
    ui.text(#{ text: "x" })
}
"#;
    for (engine, script) in engines(&STYLED, lua, rhai) {
        let module = started(engine.as_ref(), script).unwrap();
        assert_eq!(sheets(module.as_ref()), ["probe"]);

        shown(module.as_ref());
        shown(module.as_ref());

        assert_eq!(sheets(module.as_ref()), ["inner", "shared", "probe"]);
    }
}

/// A script that uses nothing old itself, beside a library and a subscription that do.
const LUA_QUIET: &str = r#"
local old = require("old")
function metadata() return { subscriptions = { "bars" } } end
function render(monitor) return ui.text({ text = "bar" }) end -- bar.name
"#;

const RHAI_QUIET: &str = r#"
import "old" as old;
fn metadata() { #{ subscriptions: ["bars"] } }
fn render(monitor) { ui.text(#{ text: "bar" }) } // bar.name
"#;

#[test]
fn old_names_of_the_script_its_libraries_and_its_metadata_are_reported_alike() {
    let files = [
        (
            ("old", "lua"),
            "return { run = function() sys.bar(\"hide\", \"a\") end }",
        ),
        (("old", "rhai"), "fn run() { sys.bar(\"hide\", \"a\"); }"),
    ];
    let expected = [DeprecatedName::Subscription, DeprecatedName::SysCommand];

    for (engine, source) in engines(&files, LUA_QUIET, RHAI_QUIET) {
        let module = started(engine.as_ref(), source).unwrap();

        assert_eq!(module.deprecated_names(), expected);
    }
}
