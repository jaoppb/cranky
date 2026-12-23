//! Tests of `ui.action.bar`, `sys.bar` and `signals.bars`: Lua and Rhai scripts build the same
//! actions, queue the same commands and read the same bars.

use cranky_config::domain::{Config, ModuleConfig, Visibility};
use cranky_events::core::PointerButton;
use cranky_events::signals::{BarSite, BarState, BarStatesMap, SignalHub, SignalKind};
use cranky_module_runtime::ports::{AnyModulePort, BarView, InitContext};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{BarName, FunctionName, ModuleName, ModuleOptions, MonitorId};
use cranky_render::styling::domain::ClassNameList;
use cranky_render::vdom::domain::{BarCommand, BarMonitors, BarVerb, UiAction, VNode};
use cranky_scripting::adapters::{LuaEngineAdapter, RhaiEngineAdapter};
use cranky_scripting::ports::ScriptEnginePort;

const LUA_TOGGLE: &str = r#"
    function init() end
    function metadata() return { subscriptions = { "bars" }, styles = {} } end
    function refresh() end
    function render(monitor)
        local bar = signals.bars and signals.bars.quick and signals.bars.quick[monitor.name]
        return ui.flex({
            class = (bar and bar.visible) and "toggle active" or "toggle",
            on_click = ui.action.bar("toggle", "quick"),
        })
    end
    function everywhere() sys.bar("hide", "quick", { monitor = "all" }) end
    function named() sys.bar("show", "quick", { monitor = "DP-2" }) end
    function listed() sys.bar("show", "quick", { monitor = { "all", "DP-2" } }) end
    function plain() sys.bar("toggle", "quick") end
    function wrong() sys.bar("open", "quick") end
"#;

const RHAI_TOGGLE: &str = r#"
    fn metadata() { #{ subscriptions: ["bars"], styles: [] } }
    fn refresh() {}
    fn render(monitor) {
        let active = "bars" in signals && "quick" in signals.bars
            && monitor.name in signals.bars.quick && signals.bars.quick[monitor.name].visible;
        ui.flex(#{
            class: if active { "toggle active" } else { "toggle" },
            on_click: ui.action.bar("toggle", "quick"),
        })
    }
    fn everywhere(ctx) { sys.bar("hide", "quick", #{ monitor: "all" }); }
    fn named(ctx) { sys.bar("show", "quick", #{ monitor: "DP-2" }); }
    fn listed(ctx) { sys.bar("show", "quick", #{ monitor: ["all", "DP-2"] }); }
    fn plain(ctx) { sys.bar("toggle", "quick"); }
    fn wrong(ctx) { sys.bar("open", "quick"); }
"#;

/// A module of `engine` running `source`.
fn module_of(engine: &dyn ScriptEnginePort, source: &str) -> Box<dyn AnyModulePort> {
    let mut module = engine.load_module("toggle", source).unwrap();
    let config = ModuleConfig::new(ModuleName::new("toggle"), ModuleOptions::default());
    let full = Config::default();
    module
        .init(&config, &InitContext::new(&full, &BarView::default()))
        .unwrap();
    module
}

/// A module of each engine.
fn both() -> [Box<dyn AnyModulePort>; 2] {
    [
        module_of(&LuaEngineAdapter::default(), LUA_TOGGLE),
        module_of(&RhaiEngineAdapter::default(), RHAI_TOGGLE),
    ]
}

/// The commands `module` queued when it ran `function`.
fn queued_by(module: &mut dyn AnyModulePort, function: &str) -> Vec<BarCommand> {
    module.call_function(&FunctionName::new(function)).unwrap();
    module.take_bar_commands()
}

fn command(verb: BarVerb, monitors: BarMonitors) -> Vec<BarCommand> {
    vec![BarCommand::new(verb, "quick".into(), Some(monitors))]
}

#[test]
fn test_sys_bar_queues_the_command_with_the_outputs_it_names() {
    for mut module in both() {
        let module = module.as_mut();
        assert_eq!(
            queued_by(module, "everywhere"),
            command(BarVerb::Hide, BarMonitors::All)
        );
        let dp2 = BarMonitors::Named(vec!["DP-2".into()]);
        assert_eq!(queued_by(module, "named"), command(BarVerb::Show, dp2));
        let listed = BarMonitors::Named(vec!["all".into(), "DP-2".into()]);
        assert_eq!(queued_by(module, "listed"), command(BarVerb::Show, listed));
        assert_eq!(module.take_bar_commands(), Vec::new());
    }
}

#[test]
fn test_sys_bar_without_outputs_acts_on_the_focused_one() {
    for mut module in both() {
        assert_eq!(
            queued_by(module.as_mut(), "plain"),
            command(BarVerb::Toggle, BarMonitors::Focused)
        );
    }
}

#[test]
fn test_sys_bar_with_an_unknown_verb_fails_the_call_and_queues_nothing() {
    for mut module in both() {
        let error = module
            .call_function(&FunctionName::new("wrong"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("unknown bar verb"), "{error}");
        assert_eq!(module.take_bar_commands(), Vec::new());
    }
}

/// The action the node `module` renders on DP-1 runs on a primary click.
fn click_action(module: &dyn AnyModulePort) -> Option<UiAction> {
    let node = module.render_on(&MonitorId::new("DP-1"));
    node.on_click()?.get(PointerButton::Left).cloned()
}

#[test]
fn test_ui_action_bar_is_a_click_action_naming_no_outputs() {
    for module in both() {
        let expected = BarCommand::new(BarVerb::Toggle, "quick".into(), None);
        assert_eq!(click_action(module.as_ref()), Some(UiAction::Bar(expected)));
    }
}

/// A hub whose `quick` bar is `visible` on DP-1.
fn hub_with_quick(visibility: Visibility) -> SignalHub {
    let hub = SignalHub::new(Config::default());
    let site = BarSite::new(BarName::new("quick").unwrap(), MonitorId::new("DP-1"));
    let states: BarStatesMap = std::iter::once((site, BarState::new(visibility))).collect();
    hub.bars_tx().send(states).unwrap();
    hub
}

fn classes(node: &VNode) -> Option<&ClassNameList> {
    node.class_names()
}

#[test]
fn test_signals_bars_tells_a_script_which_bars_are_visible_per_output() {
    for mut module in both() {
        assert_eq!(module.subscriptions(), [SignalKind::Bars]);
        let render = |module: &dyn AnyModulePort| module.render_on(&MonitorId::new("DP-1"));
        let idle = ClassNameList::parse("toggle").unwrap();
        let active = ClassNameList::parse("toggle active").unwrap();
        assert_eq!(classes(&render(module.as_ref())), Some(&idle));

        module.refresh(&hub_with_quick(Visibility::Shown), &[SignalKind::Bars]);
        assert_eq!(classes(&render(module.as_ref())), Some(&active));

        module.refresh(&hub_with_quick(Visibility::Hidden), &[SignalKind::Bars]);
        assert_eq!(classes(&render(module.as_ref())), Some(&idle));
    }
}
