//! A script that fails in `init`, `refresh`, `render` or a callback fails the same way from a Lua
//! and from a Rhai script, and one that runs does not: it is what the event loop counts.
use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_module_runtime::ports::{
    AnyModulePort, ModuleInitError, RenderContext, ScriptArgs, ScriptCtx, ScriptError,
};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{FunctionName, ModuleOptions, MonitorId};

/// A script of a Lua and of a Rhai module with the same behavior.
struct Case {
    lua: &'static str,
    rhai: &'static str,
}

const WORKING: Case = Case {
    lua: r#"
        function refresh() end
        function render(monitor) return ui.text({ text = "ok" }) end
        function click(ctx) end
    "#,
    rhai: r#"
        fn refresh() {}
        fn render(monitor) { ui.text(#{ text: "ok" }) }
        fn click(ctx) {}
    "#,
};

const FAILING: Case = Case {
    lua: r#"
        function refresh() error("boom") end
        function render(monitor) error("boom") end
        function click(ctx) error("boom") end
    "#,
    rhai: r#"
        fn refresh() { throw "boom"; }
        fn render(monitor) { throw "boom"; }
        fn click(ctx) { throw "boom"; }
    "#,
};

/// What `render` returns is no node.
const REJECTED: Case = Case {
    lua: "function render(monitor) return 42 end",
    rhai: "fn render(monitor) { 42 }",
};

/// No `render`, and a `refresh` that is not defined either.
const BARE: Case = Case { lua: "", rhai: "" };

fn modules(case: &Case) -> Vec<Box<dyn AnyModulePort>> {
    let lua = crate::adapters::lua::LuaModule::new("case".into(), case.lua.to_string());
    let rhai = crate::adapters::rhai::RhaiModule::new("case".into(), case.rhai).unwrap();
    let mut modules: Vec<Box<dyn AnyModulePort>> = vec![Box::new(lua), Box::new(rhai)];
    let config = ModuleConfig::new("case".into(), ModuleOptions::default());
    for module in &mut modules {
        module
            .init_in_main_bar(&config, &Config::default())
            .unwrap();
    }
    modules
}

fn refresh(module: &mut dyn AnyModulePort) -> Result<(), ScriptError> {
    let hub = SignalHub::new(Config::default());
    module.try_refresh(&hub, &[SignalKind::Time])
}

fn render(module: &dyn AnyModulePort) -> Result<(), ScriptError> {
    let bar = cranky_module_runtime::ports::BarView::default();
    let monitor = MonitorId::new("DP-1");
    module
        .try_render(&RenderContext::new(&monitor, &bar))
        .map(|_| ())
}

fn click(module: &mut dyn AnyModulePort) -> Result<(), ModuleInitError> {
    let args = ScriptArgs::new(ScriptCtx::click(None), &[]);
    module.call_function_with_args(&FunctionName::new("click"), &args)
}

#[test]
fn a_script_that_runs_fails_no_call() {
    for mut module in modules(&WORKING) {
        assert_eq!(refresh(module.as_mut()), Ok(()));
        assert_eq!(render(module.as_ref()), Ok(()));
        assert_eq!(click(module.as_mut()), Ok(()));
    }
}

#[test]
fn a_script_that_throws_fails_each_call() {
    for mut module in modules(&FAILING) {
        assert_eq!(refresh(module.as_mut()), Err(ScriptError));
        assert_eq!(render(module.as_ref()), Err(ScriptError));
        assert!(click(module.as_mut()).is_err());
    }
}

#[test]
fn a_render_that_returns_no_node_fails() {
    for module in modules(&REJECTED) {
        assert_eq!(render(module.as_ref()), Err(ScriptError));
    }
}

#[test]
fn a_script_with_no_refresh_does_not_fail_it() {
    for mut module in modules(&BARE) {
        assert_eq!(refresh(module.as_mut()), Ok(()));
    }
}

#[test]
fn a_failing_init_fails_the_load_in_both_engines() {
    let lua = crate::adapters::lua::LuaModule::new(
        "case".into(),
        r#"function init() error("boom") end"#.to_string(),
    );
    let rhai =
        crate::adapters::rhai::RhaiModule::new("case".into(), r#"fn init() { throw "boom"; }"#)
            .unwrap();
    let mut modules: Vec<Box<dyn AnyModulePort>> = vec![Box::new(lua), Box::new(rhai)];
    let config = ModuleConfig::new("case".into(), ModuleOptions::default());
    for module in &mut modules {
        let error = module
            .init_in_main_bar(&config, &Config::default())
            .unwrap_err();
        assert!(error.to_string().contains("boom"), "{error}");
    }
}
