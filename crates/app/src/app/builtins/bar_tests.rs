//! Tests of the `bar` global: Lua and Rhai scripts see the same bar, the one `init` was given
//! outside of `render` and the one the render context names inside it.

use cranky_config::domain::{Config, ModuleConfig};
use cranky_module_runtime::ports::{AnyModulePort, BarView, InitContext, RenderContext};
use cranky_primitives::{BarName, Edge, FunctionName, ModuleName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::VNodeKind;
use cranky_scripting::adapters::{LuaEngineAdapter, RhaiEngineAdapter};
use cranky_scripting::ports::ScriptEnginePort;

/// Renders the bar as `name|edge|orientation|size`; `report` fails with the same text so a test
/// reads what a handler sees.
const LUA_PROBE: &str = r#"
    function init() end
    function metadata() return { subscriptions = {}, styles = {} } end
    function refresh() end
    local function describe()
        return bar.name .. "|" .. bar.edge .. "|" .. bar.orientation .. "|" .. bar.size
    end
    function report() error(describe()) end
    function render(monitor) return ui.text({ text = describe() }) end
"#;

/// The Rhai twin of [`LUA_PROBE`]; a Rhai function reads the scope's `bar` only in its own body.
const RHAI_PROBE: &str = r#"
    fn metadata() { #{ subscriptions: [], styles: [] } }
    fn refresh() {}
    fn report() { throw bar.name + "|" + bar.edge + "|" + bar.orientation + "|" + bar.size; }
    fn render(monitor) { ui.text(bar.name + "|" + bar.edge + "|" + bar.orientation + "|" + bar.size) }
"#;

/// A module of `engine` running `source`, initialised as one of `bar`.
fn module_in(engine: &dyn ScriptEnginePort, source: &str, bar: &BarView) -> Box<dyn AnyModulePort> {
    let mut module = engine.load_module("bar_probe", source).unwrap();
    let config = ModuleConfig::new(ModuleName::new("bar_probe"), ModuleOptions::default());
    module
        .init(&config, &InitContext::new(&Config::default(), bar))
        .unwrap();
    module
}

/// What `module` renders on DP-1 for a render context naming `bar`.
fn rendered(module: &dyn AnyModulePort, bar: &BarView) -> String {
    let monitor = MonitorId::new("DP-1");
    let node = module.render(&RenderContext::new(&monitor, bar));
    let VNodeKind::Text { text } = node.kind() else {
        panic!("Expected a text node, got {:?}", node.tag());
    };
    text.as_str().to_string()
}

/// What a handler of `module` sees as `bar`.
fn seen_by_handler(module: &mut dyn AnyModulePort) -> String {
    let error = module
        .call_function(&FunctionName::new("report"))
        .unwrap_err();
    error.to_string()
}

/// A module of each engine, initialised as one of `bar`.
fn both_in(bar: &BarView) -> [Box<dyn AnyModulePort>; 2] {
    [
        module_in(&LuaEngineAdapter, LUA_PROBE, bar),
        module_in(&RhaiEngineAdapter, RHAI_PROBE, bar),
    ]
}

fn view(name: &str, edge: Edge, size: u32) -> BarView {
    BarView::new(BarName::new(name).unwrap(), edge, size)
}

#[test]
fn test_render_sees_the_bar_of_its_context_in_both_engines() {
    let base = view("side", Edge::Right, 40);
    let for_monitor = view("side", Edge::Left, 55);
    for module in both_in(&base) {
        assert_eq!(
            rendered(module.as_ref(), &for_monitor),
            "side|left|vertical|55"
        );
    }
}

#[test]
fn test_handlers_see_the_base_bar_before_and_after_a_render() {
    let base = view("side", Edge::Right, 40);
    let for_monitor = view("other", Edge::Bottom, 20);
    for mut module in both_in(&base) {
        assert!(seen_by_handler(module.as_mut()).contains("side|right|vertical|40"));
        assert_eq!(
            rendered(module.as_ref(), &for_monitor),
            "other|bottom|horizontal|20"
        );
        assert!(
            seen_by_handler(module.as_mut()).contains("side|right|vertical|40"),
            "the render's bar leaked into a handler"
        );
    }
}

#[test]
fn test_every_edge_reports_its_name_and_orientation() {
    let edges = [
        (Edge::Top, "top|horizontal"),
        (Edge::Bottom, "bottom|horizontal"),
        (Edge::Left, "left|vertical"),
        (Edge::Right, "right|vertical"),
    ];
    for (edge, expected) in edges {
        let bar = view("main", edge, 30);
        for module in both_in(&bar) {
            assert_eq!(
                rendered(module.as_ref(), &bar),
                format!("main|{expected}|30")
            );
        }
    }
}

#[test]
fn test_an_unmeasured_size_reads_zero_in_both_engines() {
    let bar = view("main", Edge::Top, 0);
    for module in both_in(&bar) {
        assert_eq!(rendered(module.as_ref(), &bar), "main|top|horizontal|0");
    }
}
