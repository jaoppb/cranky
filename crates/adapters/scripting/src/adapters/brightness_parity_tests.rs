//! `sys.brightness` queues the same requests from a Lua and from a Rhai script.
use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::state::brightness::{BrightnessChange, BrightnessRequest};
use cranky_module_runtime::ports::AnyModulePort;
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{FunctionName, ModuleOptions};

/// The changes a Lua module and a Rhai module queue when their `queue` function runs the `lua` and
/// the `rhai` body.
fn brightness_requests(lua: &str, rhai: &str) -> [Vec<BrightnessRequest>; 2] {
    let mut lua_module = crate::adapters::lua::LuaModule::new(
        "brightness".into(),
        format!("function queue() {lua} end function render(monitor) end"),
    );
    let mut rhai_module = crate::adapters::rhai::RhaiModule::new(
        "brightness".into(),
        &format!("fn queue(ctx) {{ {rhai} }} fn render(monitor) {{ }}"),
    )
    .unwrap();
    let config = ModuleConfig::new("brightness".into(), ModuleOptions::default());
    lua_module
        .init_in_main_bar(&config, &Config::default())
        .unwrap();
    rhai_module
        .init_in_main_bar(&config, &Config::default())
        .unwrap();
    let queue = FunctionName::new("queue");
    lua_module.call_function(&queue).unwrap();
    rhai_module.call_function(&queue).unwrap();
    [
        lua_module.take_brightness_requests(),
        rhai_module.take_brightness_requests(),
    ]
}

#[test]
fn test_both_engines_queue_the_same_brightness_requests() {
    let [from_lua, from_rhai] = brightness_requests(
        r#"sys.brightness.set("eDP-1", 40) sys.brightness.step("eDP-1", -5.6) sys.brightness.step("DP-1", 5)"#,
        r#"sys.brightness.set("eDP-1", 40); sys.brightness.step("eDP-1", -5.6); sys.brightness.step("DP-1", 5);"#,
    );
    let expected = [
        BrightnessRequest::new("eDP-1", BrightnessChange::Set(40)),
        BrightnessRequest::new("eDP-1", BrightnessChange::Step(-6)),
        BrightnessRequest::new("DP-1", BrightnessChange::Step(5)),
    ];
    assert_eq!(from_lua, expected);
    assert_eq!(from_rhai, expected);
}

#[test]
fn test_a_script_that_queues_nothing_leaves_both_queues_empty() {
    let [from_lua, from_rhai] = brightness_requests("", "");
    assert_eq!(from_lua, Vec::new());
    assert_eq!(from_rhai, Vec::new());
}
