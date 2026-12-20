//! The render stats of a built-in module, each one run against both the Lua and the Rhai script,
//! which time the `script` segment the same way because the pipeline times the port's `render`.

use super::tests::{get_test_env, init_builtin};
use cranky_module_runtime::domain::{RenderPipeline, Segment};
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
