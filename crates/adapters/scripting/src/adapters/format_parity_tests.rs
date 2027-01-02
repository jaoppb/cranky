//! `sys.format` writes the same text, and fails the same way, from a Lua and from a Rhai script.
use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_module_runtime::ports::{AnyModulePort, ScriptArgs, ScriptCtx};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{FunctionName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::VNodeKind;
use cranky_time::LocalTime;

/// The Lua script of every case: `render` joins the pure calls with `|`, and each function is one
/// failing call.
const LUA: &str = r#"
function render(monitor)
    local parts = {
        sys.format.bytes(1536),
        sys.format.bytes(1536.0),
        sys.format.number(0.25, 1),
        sys.format.number(7, 2),
        sys.format.number(62.5, 0),
        sys.format.pad(5, 2),
        sys.format.pad(-5, 3),
        sys.format.truncate("Isolated Web    Content", 16),
        sys.format.truncate("abcdef", 5, "..."),
        sys.format.truncate("abcdef", 2, "..."),
        sys.format.slug("special:magic"),
        sys.format.upper("Répondre à tout: straße"),
        sys.format.time("%Y-%m-%d %T"),
    }
    return ui.text({ text = table.concat(parts, "|") })
end
function bad_number(ctx) sys.format.number("abc", 1) end
function bad_pad(ctx) sys.format.pad(1.5, 2) end
function bad_truncate(ctx) sys.format.truncate("abc", 2, 7) end
function bad_slug(ctx) sys.format.slug(12) end
function bad_upper(ctx) sys.format.upper(12) end
function absent_bytes(ctx) sys.format.bytes(nil) end
function old_time(ctx) sys.time.format("%H") end
"#;

/// The Rhai script of every case, the same as `LUA`.
const RHAI: &str = r#"
fn render(monitor) {
    let parts = [
        sys.format.bytes(1536),
        sys.format.bytes(1536.0),
        sys.format.number(0.25, 1),
        sys.format.number(7, 2),
        sys.format.number(62.5, 0),
        sys.format.pad(5, 2),
        sys.format.pad(-5, 3),
        sys.format.truncate("Isolated Web    Content", 16),
        sys.format.truncate("abcdef", 5, "..."),
        sys.format.truncate("abcdef", 2, "..."),
        sys.format.slug("special:magic"),
        sys.format.upper("Répondre à tout: straße"),
        sys.format.time("%Y-%m-%d %T"),
    ];
    let joined = parts[0];
    for part in parts.extract(1) { joined += "|" + part; }
    ui.text(#{ text: joined })
}
fn bad_number(ctx) { sys.format.number("abc", 1); }
fn bad_pad(ctx) { sys.format.pad(1.5, 2); }
fn bad_truncate(ctx) { sys.format.truncate("abc", 2, 7); }
fn bad_slug(ctx) { sys.format.slug(12); }
fn bad_upper(ctx) { sys.format.upper(12); }
fn absent_bytes(ctx) { sys.format.bytes(()); }
fn old_time(ctx) { sys.time.format("%H"); }
"#;

/// A Lua and a Rhai module running `LUA` and `RHAI`, both initialized.
fn modules() -> Vec<Box<dyn AnyModulePort>> {
    let lua = crate::adapters::lua::LuaModule::new("format".into(), LUA.into());
    let rhai = crate::adapters::rhai::RhaiModule::new("format".into(), RHAI).unwrap();
    let mut modules: Vec<Box<dyn AnyModulePort>> = vec![Box::new(lua), Box::new(rhai)];
    let config = ModuleConfig::new("format".into(), ModuleOptions::default());
    for module in &mut modules {
        module
            .init_in_main_bar(&config, &Config::default())
            .unwrap();
    }
    modules
}

/// Calls `function` on `module`, returning the script error it raised.
fn call(module: &mut dyn AnyModulePort, function: &str) -> Result<(), String> {
    let args = ScriptArgs::new(ScriptCtx::click(None), &[]);
    module
        .call_function_with_args(&FunctionName::new(function), &args)
        .map_err(|error| error.to_string())
}

/// What `render` shows.
fn shown(module: &dyn AnyModulePort) -> String {
    let node = module.render_on(&MonitorId::new("DP-1"));
    let VNodeKind::Text { text } = node.kind() else {
        panic!("Expected a text node");
    };
    text.as_str().to_string()
}

/// Refreshes `module` with a `time` signal at `seconds`.
fn send_time(module: &mut dyn AnyModulePort, seconds: i64) {
    let hub = SignalHub::new(Config::default());
    hub.time_tx().send(LocalTime::utc(seconds)).unwrap();
    module.refresh(&hub, &[SignalKind::Time]);
}

#[test]
fn test_every_format_call_writes_the_same_text_in_both_engines() {
    let expected = "1.5 KB|1.5 KB|0.2|7.00|62|05|-05|Isolated Web…|ab...|..|special-magic|RÉPONDRE À TOUT: STRASSE|";
    for mut module in modules() {
        send_time(module.as_mut(), 1_785_249_045);
        assert_eq!(
            shown(module.as_ref()),
            format!("{expected}2026-07-28 14:30:45")
        );
    }
}

#[test]
fn test_format_time_writes_the_time_of_the_latest_signal_in_both_engines() {
    for mut module in modules() {
        send_time(module.as_mut(), 1_785_249_045);
        assert!(shown(module.as_ref()).ends_with("2026-07-28 14:30:45"));
        send_time(module.as_mut(), 1_785_249_100);
        assert!(shown(module.as_ref()).ends_with("2026-07-28 14:31:40"));
    }
}

#[test]
fn test_a_wrong_argument_fails_the_call_with_the_same_message_in_both_engines() {
    let cases = [
        (
            "bad_number",
            "sys.format.number: expected value to be a number",
        ),
        (
            "bad_pad",
            "sys.format.pad: expected value to be a whole number",
        ),
        (
            "bad_truncate",
            "sys.format.truncate: expected ellipsis to be a string",
        ),
        ("bad_slug", "sys.format.slug: expected text to be a string"),
        (
            "bad_upper",
            "sys.format.upper: expected text to be a string",
        ),
    ];
    for mut module in modules() {
        for (function, message) in cases {
            let error = call(module.as_mut(), function).unwrap_err();
            assert!(error.contains(message), "{function}: {error}");
        }
    }
}

#[test]
fn test_absent_arguments_fail_except_the_ellipsis_in_both_engines() {
    for mut module in modules() {
        let error = call(module.as_mut(), "absent_bytes").unwrap_err();
        assert!(error.contains("sys.format.bytes: expected value to be a number"));
    }
    let lua = crate::adapters::lua::LuaModule::new(
        "format".into(),
        r#"function render(monitor) return ui.text({ text = sys.format.truncate("abcdef", 3, nil) }) end"#
            .into(),
    );
    let rhai = crate::adapters::rhai::RhaiModule::new(
        "format".into(),
        r#"fn render(monitor) { ui.text(#{ text: sys.format.truncate("abcdef", 3, ()) }) }"#,
    )
    .unwrap();
    let config = ModuleConfig::new("format".into(), ModuleOptions::default());
    let mut modules: Vec<Box<dyn AnyModulePort>> = vec![Box::new(lua), Box::new(rhai)];
    for module in &mut modules {
        module
            .init_in_main_bar(&config, &Config::default())
            .unwrap();
        assert_eq!(shown(module.as_ref()), "ab…");
    }
}

#[test]
fn test_sys_time_has_no_format_in_both_engines() {
    for mut module in modules() {
        assert!(call(module.as_mut(), "old_time").is_err());
    }
}

/// A Lua script whose render compares `sys.format.number` with `string.format` over ties.
const LUA_PRINTF: &str = r#"
function render(monitor)
    local cases = { {0.25, 1}, {0.35, 1}, {2.5, 0}, {62.5, 0}, {-0.04, 1}, {1.005, 2}, {1234.5678, 3} }
    for _, case in ipairs(cases) do
        local ours = sys.format.number(case[1], case[2])
        local theirs = string.format("%." .. case[2] .. "f", case[1])
        if ours ~= theirs then
            return ui.text({ text = ours .. " ~= " .. theirs })
        end
    end
    return ui.text({ text = "same" })
end
"#;

#[test]
fn test_number_prints_what_lua_string_format_prints() {
    let mut module = crate::adapters::lua::LuaModule::new("format".into(), LUA_PRINTF.into());
    let config = ModuleConfig::new("format".into(), ModuleOptions::default());
    module
        .init_in_main_bar(&config, &Config::default())
        .unwrap();
    assert_eq!(shown(&module), "same");
}

/// A Lua script that shows the items `sys.format.level` picks, and fails on wrong arguments.
const LUA_LEVEL: &str = r#"
function render(monitor)
    local items = { "low", "mid", "high" }
    local parts = {
        sys.format.level(0, items),
        sys.format.level(34, items),
        sys.format.level(100, items),
        sys.format.level(12.5, items),
        tostring(sys.format.level(50, { 1, 2 })),
        tostring(sys.format.level(50, {}) == nil),
    }
    return ui.text({ text = table.concat(parts, "|") })
end
function bad_value(ctx) sys.format.level("50", { "a" }) end
function bad_items(ctx) sys.format.level(50, "a") end
"#;

/// The Rhai script of the same cases as `LUA_LEVEL`.
const RHAI_LEVEL: &str = r#"
fn render(monitor) {
    let items = ["low", "mid", "high"];
    let text = sys.format.level(0, items);
    text += "|" + sys.format.level(34, items);
    text += "|" + sys.format.level(100, items);
    text += "|" + sys.format.level(12.5, items);
    text += "|" + sys.format.level(50, [1, 2]).to_string();
    text += "|" + (sys.format.level(50, []) == ()).to_string();
    ui.text(#{ text: text })
}
fn bad_value(ctx) { sys.format.level("50", ["a"]); }
fn bad_items(ctx) { sys.format.level(50, "a"); }
"#;

#[test]
fn test_level_picks_the_same_item_and_fails_the_same_way_in_both_engines() {
    let lua = crate::adapters::lua::LuaModule::new("format".into(), LUA_LEVEL.into());
    let rhai = crate::adapters::rhai::RhaiModule::new("format".into(), RHAI_LEVEL).unwrap();
    let mut modules: Vec<Box<dyn AnyModulePort>> = vec![Box::new(lua), Box::new(rhai)];
    let config = ModuleConfig::new("format".into(), ModuleOptions::default());
    let cases = [
        (
            "bad_value",
            "sys.format.level: expected value to be a number",
        ),
        ("bad_items", "sys.format.level: expected items to be a list"),
    ];
    for module in &mut modules {
        module
            .init_in_main_bar(&config, &Config::default())
            .unwrap();
        assert_eq!(shown(module.as_ref()), "low|mid|high|low|2|true");
        for (function, message) in cases {
            let error = call(module.as_mut(), function).unwrap_err();
            assert!(error.contains(message), "{function}: {error}");
        }
    }
}
