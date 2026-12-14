//! The context a callback receives, in Lua and in Rhai: the engines build it by different code,
//! so the same call must read the same fields, with the same types, in both.
use crate::adapters::lua::LuaModule;
use crate::adapters::rhai::RhaiModule;
use cranky_config::domain::{Config, ModuleConfig};
use cranky_module_runtime::ports::{AnyModulePort, ScriptArgs, ScriptCtx};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{FunctionName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::{ScriptValue, VNodeKind};

const LUA: &str = r#"
    seen = "none"
    local function show(value)
        if value == nil then return "absent" end
        return (math.type(value) or type(value)) .. ":" .. tostring(value)
    end
    function f(ctx, bound)
        seen = table.concat({
            show(ctx.event), show(ctx.monitor), show(ctx.axis), show(ctx.amount),
            show(ctx.value), show(ctx.phase), show(bound),
        }, " ")
    end
    function render(monitor) return ui.text(seen) end
"#;

const RHAI: &str = r#"
    let seen = "none";
    fn show(value) {
        if value == () { return "absent"; }
        let kind = type_of(value);
        let kind = if kind == "f64" { "float" } else if kind == "i64" { "integer" } else if kind == "string" { "string" } else { kind };
        `${kind}:${value}`
    }
    fn f(ctx, bound) {
        seen = show(ctx.event) + " " + show(ctx.monitor) + " " + show(ctx.axis) + " "
            + show(ctx.amount) + " " + show(ctx.value) + " " + show(ctx.phase) + " " + show(bound);
    }
    fn render(monitor) { ui.text(seen) }
"#;

/// What `f` saw when called with `args`, from the Lua script and from the Rhai one.
fn seen_by_both(args: &ScriptArgs) -> (String, String) {
    let config = ModuleConfig::new("ctx".into(), ModuleOptions::default());
    let mut lua = LuaModule::new("ctx".to_string(), LUA.to_string());
    lua.init_in_main_bar(&config, &Config::default()).unwrap();
    let mut rhai = RhaiModule::new("ctx".into(), RHAI).unwrap();
    rhai.init_in_main_bar(&config, &Config::default()).unwrap();
    lua.call_function_with_args(&FunctionName::new("f"), args)
        .unwrap();
    rhai.call_function_with_args(&FunctionName::new("f"), args)
        .unwrap();
    (text(&lua), text(&rhai))
}

fn text(module: &dyn AnyModulePort) -> String {
    let node = module.render_on(&MonitorId::new("DP-1"));
    let VNodeKind::Text { text } = node.kind() else {
        panic!("expected a text node");
    };
    text.as_str().to_string()
}

fn assert_both(args: &ScriptArgs, expected: &str) {
    let (lua, rhai) = seen_by_both(args);
    assert_eq!(lua, expected, "lua");
    assert_eq!(rhai, expected, "rhai");
}

/// `ctx` with one nil bound value, as the Rhai script takes a parameter for each argument.
fn with_nil_bound(ctx: ScriptCtx) -> ScriptArgs {
    ScriptArgs::new(ctx, &[ScriptValue::Nil])
}

fn monitor() -> MonitorId {
    MonitorId::new("DP-1")
}

#[test]
fn a_click_context_has_the_event_and_the_monitor_only() {
    let args = with_nil_bound(ScriptCtx::click(Some(&monitor())));
    assert_both(
        &args,
        "string:click string:DP-1 absent absent absent absent absent",
    );
}

#[test]
fn a_context_without_a_monitor_has_no_monitor_field() {
    let args = with_nil_bound(ScriptCtx::click(None));
    assert_both(
        &args,
        "string:click absent absent absent absent absent absent",
    );
}

#[test]
fn a_dismiss_context_has_the_event_and_the_monitor_only() {
    let args = with_nil_bound(ScriptCtx::dismiss(&monitor()));
    assert_both(
        &args,
        "string:dismiss string:DP-1 absent absent absent absent absent",
    );
}

#[test]
fn a_scroll_context_adds_the_axis_and_a_float_amount() {
    let args = with_nil_bound(ScriptCtx::scroll(&monitor(), "horizontal", -2.0));
    assert_both(
        &args,
        "string:scroll string:DP-1 string:horizontal float:-2.0 absent absent absent",
    );
}

#[test]
fn a_slider_context_adds_a_float_value_and_the_phase() {
    let args = with_nil_bound(ScriptCtx::slider(&monitor(), 40.0, "drag"));
    assert_both(
        &args,
        "string:slider string:DP-1 absent absent float:40.0 string:drag absent",
    );
}

#[test]
fn the_bound_values_follow_the_context() {
    let bound = [ScriptValue::Integer(3)];
    let args = ScriptArgs::new(ScriptCtx::slider(&monitor(), 1.5, "end"), &bound);
    assert_both(
        &args,
        "string:slider string:DP-1 absent absent float:1.5 string:end integer:3",
    );
}
