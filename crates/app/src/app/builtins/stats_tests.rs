//! The render stats of a built-in module, each one run against both the Lua and the Rhai script,
//! which time the `script` segment the same way because the pipeline times the port's `render`.

use super::tests::{get_test_env, init_builtin};
use cranky_module_runtime::domain::{RenderPipeline, ScriptErrorKind, Segment};
use cranky_module_runtime::ports::AnyModulePort;
use cranky_module_runtime::test_support::{MockLayoutEngine, PipelineFixture, process_monitor};
use cranky_primitives::{ModuleOptions, MonitorId};
use std::time::Duration;

#[test]
fn test_a_lua_and_a_rhai_module_both_record_a_script_total() {
    for engine in ["lua", "rhai"] {
        let env = get_test_env();
        let module = init_builtin(&env, ("clock", engine), ModuleOptions::default());
        let mut pipeline = RenderPipeline::new();
        let mut fixture = PipelineFixture::<MockLayoutEngine>::default();
        let monitor = MonitorId::new("DP-1");
        process_monitor(&mut pipeline, module.as_ref(), fixture.ctx(&monitor));

        let row = pipeline
            .stats()
            .snapshot()
            .remove(&monitor)
            .unwrap_or_else(|| panic!("{engine}: no row for DP-1"));
        let script = row.segment(Segment::Script);
        assert_eq!(script.count(), 1, "{engine}");
        assert!(script.total() > Duration::ZERO, "{engine}");
        assert_eq!(script.max(), script.total(), "{engine}");
    }
}

/// A module of `engine` with the `render` `lua` or `rhai` gives, initialised in the default bar.
fn script_module(engine: &str, lua: &str, rhai: &str) -> Box<dyn AnyModulePort> {
    use cranky_config::domain::{Config, ModuleConfig};
    use cranky_module_runtime::test_support::ModulePortExt;
    let mut module: Box<dyn AnyModulePort> = if engine == "lua" {
        Box::new(cranky_scripting::adapters::lua::LuaModule::new(
            "case".into(),
            lua.to_string(),
        ))
    } else {
        Box::new(cranky_scripting::adapters::rhai::RhaiModule::new("case".into(), rhai).unwrap())
    };
    let config = ModuleConfig::new("case".into(), ModuleOptions::default());
    module
        .init_in_main_bar(&config, &Config::default())
        .unwrap();
    module
}

#[test]
fn test_a_failing_script_moves_the_render_error_count_by_one_in_each_engine_and_a_passing_one_does_not()
 {
    for engine in ["lua", "rhai"] {
        let failing = script_module(
            engine,
            r#"function render(monitor) error("boom") end"#,
            r#"fn render(monitor) { throw "boom"; }"#,
        );
        let passing = script_module(
            engine,
            r#"function render(monitor) return ui.text({ text = "ok" }) end"#,
            r#"fn render(monitor) { ui.text(#{ text: "ok" }) }"#,
        );
        let monitor = MonitorId::new("DP-1");
        let mut failed = RenderPipeline::new();
        let mut passed = RenderPipeline::new();
        let mut fixture = PipelineFixture::<MockLayoutEngine>::default();
        process_monitor(&mut failed, failing.as_ref(), fixture.ctx(&monitor));
        process_monitor(&mut passed, passing.as_ref(), fixture.ctx(&monitor));

        assert_eq!(
            failed.stats().script_errors(),
            [(ScriptErrorKind::Render, 1)],
            "{engine}"
        );
        assert_eq!(passed.stats().script_errors().len(), 0, "{engine}");
    }
}
