//! `sys.popup` keeps the same popup state, and fails the same way, from a Lua and from a Rhai
//! script.
use crate::adapters::test_support::hub_with_monitors;
use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::signals::ProcessWatch;
use cranky_module_runtime::ports::{AnyModulePort, ScriptArgs, ScriptCtx};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{FunctionName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::VNodeKind;

/// The Lua script of every case: `render` tells the popup state of its monitor and of all.
const LUA: &str = r#"
function toggle_popup(ctx) sys.popup.toggle(ctx.monitor) end
function close_popup(ctx) sys.popup.close(ctx.monitor) end
function toggle_by_id(ctx) sys.popup.toggle("DP-1") end
function toggle_number(ctx) sys.popup.toggle(42) end
function render(monitor)
    local own = sys.popup.is_open(monitor) and "open" or "closed"
    local all = sys.popup.any_open() and "any" or "none"
    return ui.text({ text = own .. "|" .. all })
end
"#;

/// The Rhai script of every case, the same as `LUA`.
const RHAI: &str = r#"
fn toggle_popup(ctx) { sys.popup.toggle(ctx.monitor); }
fn close_popup(ctx) { sys.popup.close(ctx.monitor); }
fn toggle_by_id(ctx) { sys.popup.toggle("DP-1"); }
fn toggle_number(ctx) { sys.popup.toggle(42); }
fn render(monitor) {
    let own = if sys.popup.is_open(monitor) { "open" } else { "closed" };
    let all = if sys.popup.any_open() { "any" } else { "none" };
    ui.text(#{ text: `${own}|${all}` })
}
"#;

/// The `on_popup_dismiss` of the cases that have one, the same in both engines.
const LUA_DISMISS: &str =
    "function on_popup_dismiss(ctx) sys.metrics.watch_processes(sys.popup.any_open()) end";
const RHAI_DISMISS: &str =
    "fn on_popup_dismiss(ctx) { sys.metrics.watch_processes(sys.popup.any_open()); }";

/// A Lua and a Rhai module running the script of the case plus `extra`, both initialized.
fn modules(extra: [&str; 2]) -> Vec<Box<dyn AnyModulePort>> {
    let lua = crate::adapters::lua::LuaModule::new("popup".into(), format!("{LUA}{}", extra[0]));
    let rhai =
        crate::adapters::rhai::RhaiModule::new("popup".into(), &format!("{RHAI}{}", extra[1]))
            .unwrap();
    let mut modules: Vec<Box<dyn AnyModulePort>> = vec![Box::new(lua), Box::new(rhai)];
    let config = ModuleConfig::new("popup".into(), ModuleOptions::default());
    for module in &mut modules {
        module
            .init_in_main_bar(&config, &Config::default())
            .unwrap();
    }
    modules
}

/// Calls `function` on `module` with a click on `monitor`, if it has one.
fn click(
    module: &mut dyn AnyModulePort,
    function: &str,
    monitor: Option<&str>,
) -> Result<(), String> {
    let monitor = monitor.map(MonitorId::new);
    let args = ScriptArgs::new(ScriptCtx::click(monitor.as_ref()), &[]);
    let name = FunctionName::new(function);
    module
        .call_function_with_args(&name, &args)
        .map_err(|error| error.to_string())
}

/// Calls `on_popup_dismiss` on `module` with a dismissal on `monitor`.
fn dismiss(module: &mut dyn AnyModulePort, monitor: &str) {
    let args = ScriptArgs::new(ScriptCtx::dismiss(&MonitorId::new(monitor)), &[]);
    let name = FunctionName::new("on_popup_dismiss");
    module.call_function_with_args(&name, &args).unwrap();
}

/// What `render` shows on `monitor`: `own|all`, with the state of that monitor and of any.
fn shown(module: &dyn AnyModulePort, monitor: &str) -> String {
    let node = module.render_on(&MonitorId::new(monitor));
    let VNodeKind::Text { text } = node.kind() else {
        panic!("Expected a text node");
    };
    text.as_str().to_string()
}

#[test]
fn test_a_toggle_opens_and_closes_the_popup_of_one_monitor_in_both_engines() {
    for mut module in modules(["", ""]) {
        assert_eq!(shown(module.as_ref(), "DP-1"), "closed|none");
        click(module.as_mut(), "toggle_popup", Some("DP-1")).unwrap();
        assert_eq!(shown(module.as_ref(), "DP-1"), "open|any");
        assert_eq!(shown(module.as_ref(), "DP-2"), "closed|any");
        click(module.as_mut(), "toggle_popup", Some("DP-1")).unwrap();
        assert_eq!(shown(module.as_ref(), "DP-1"), "closed|none");
    }
}

#[test]
fn test_a_monitor_object_and_its_id_name_the_same_popup_in_both_engines() {
    for mut module in modules(["", ""]) {
        module.refresh(&hub_with_monitors(), &[]);
        click(module.as_mut(), "toggle_by_id", None).unwrap();
        assert_eq!(shown(module.as_ref(), "DP-1"), "open|any");
        click(module.as_mut(), "toggle_popup", Some("DP-1")).unwrap();
        assert_eq!(shown(module.as_ref(), "DP-1"), "closed|none");
    }
}

#[test]
fn test_a_dismissal_closes_the_popup_of_a_script_without_on_popup_dismiss_in_both_engines() {
    for mut module in modules(["", ""]) {
        click(module.as_mut(), "toggle_popup", Some("DP-1")).unwrap();
        click(module.as_mut(), "toggle_popup", Some("DP-2")).unwrap();
        dismiss(module.as_mut(), "DP-1");
        assert_eq!(shown(module.as_ref(), "DP-1"), "closed|any");
        assert_eq!(shown(module.as_ref(), "DP-2"), "open|any");
    }
}

#[test]
fn test_on_popup_dismiss_runs_after_the_popup_closed_in_both_engines() {
    for mut module in modules([LUA_DISMISS, RHAI_DISMISS]) {
        click(module.as_mut(), "toggle_popup", Some("DP-1")).unwrap();
        dismiss(module.as_mut(), "DP-1");
        assert_eq!(module.take_process_watch(), Some(ProcessWatch::Stop));
    }
}

#[test]
fn test_close_and_a_missing_monitor_change_nothing_in_both_engines() {
    for mut module in modules(["", ""]) {
        click(module.as_mut(), "close_popup", Some("DP-1")).unwrap();
        click(module.as_mut(), "toggle_popup", None).unwrap();
        click(module.as_mut(), "close_popup", None).unwrap();
        assert_eq!(shown(module.as_ref(), "DP-1"), "closed|none");
    }
}

#[test]
fn test_a_value_that_is_no_monitor_fails_the_call_in_both_engines() {
    for mut module in modules(["", ""]) {
        let error = click(module.as_mut(), "toggle_number", None).unwrap_err();
        assert!(
            error.contains("sys.popup.toggle: expected a monitor or its id"),
            "{error}"
        );
        assert_eq!(shown(module.as_ref(), "DP-1"), "closed|none");
    }
}
