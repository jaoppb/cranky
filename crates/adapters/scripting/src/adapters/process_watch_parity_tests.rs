//! `sys.metrics.watch_processes` records the same request from a Lua and from a Rhai script.
use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::signals::ProcessWatch;
use cranky_module_runtime::ports::AnyModulePort;
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{FunctionName, ModuleOptions};

/// The request each engine holds after its `call` function ran the `lua` and the `rhai` body.
fn watch_after(lua: &str, rhai: &str) -> [Option<ProcessWatch>; 2] {
    let mut lua_module = crate::adapters::lua::LuaModule::new(
        "metrics".into(),
        format!("function watch() {lua} end function render(monitor) end"),
    );
    let mut rhai_module = crate::adapters::rhai::RhaiModule::new(
        "metrics".into(),
        &format!("fn watch(ctx) {{ {rhai} }} fn render(monitor) {{ }}"),
    )
    .unwrap();
    let config = ModuleConfig::new("metrics".into(), ModuleOptions::default());
    lua_module
        .init_in_main_bar(&config, &Config::default())
        .unwrap();
    rhai_module
        .init_in_main_bar(&config, &Config::default())
        .unwrap();
    let watch = FunctionName::new("watch");
    lua_module.call_function(&watch).unwrap();
    rhai_module.call_function(&watch).unwrap();
    [
        lua_module.take_process_watch(),
        rhai_module.take_process_watch(),
    ]
}

#[test]
fn test_both_engines_record_the_latest_watch_and_hand_it_over_once() {
    let [from_lua, from_rhai] = watch_after(
        "sys.metrics.watch_processes(true)",
        "sys.metrics.watch_processes(true);",
    );
    assert_eq!(from_lua, Some(ProcessWatch::Start));
    assert_eq!(from_rhai, Some(ProcessWatch::Start));
    let [from_lua, from_rhai] = watch_after(
        "sys.metrics.watch_processes(true) sys.metrics.watch_processes(false)",
        "sys.metrics.watch_processes(true); sys.metrics.watch_processes(false);",
    );
    assert_eq!(from_lua, Some(ProcessWatch::Stop));
    assert_eq!(from_rhai, Some(ProcessWatch::Stop));
}

#[test]
fn test_a_script_that_never_calls_it_holds_no_request() {
    assert_eq!(watch_after("", ""), [None, None]);
}
