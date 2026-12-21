//! A Rhai module through `AnyModulePort`: the monitor its `render` gets, the node a failing
//! `render` falls back to, the functions it calls by name and the `config` it reads.
use super::support::{call_error, init_module, rendered_text};
use crate::adapters::rhai::RhaiModule;
use crate::adapters::test_support::hub_with_monitors;
use cranky_config::domain::{BarConfig, BarSize, BarsConfig, Config, ModuleConfig};
use cranky_module_runtime::ports::{AnyModulePort, ScriptArgs, ScriptCtx};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{DynamicValue, FunctionName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::{NodeTag, ScriptNumber, ScriptValue};

#[test]
fn test_rhai_render_gets_the_refreshed_monitor_or_one_from_its_id() {
    let mut module = init_module(
        "monitors",
        r"fn render(monitor) { ui.text(`${monitor.id}|${monitor.name}|${monitor.scale}|${monitor.is_focused}|${monitor.active_workspace_id}`) }",
    );
    module.refresh(&hub_with_monitors(), &[]);
    for (monitor, expected) in [
        ("DP-1", "DP-1|DP-1|2.0|true|4"),
        ("DP-2", "DP-2|DP-2|1.5|false|"),
        ("HDMI-A-1", "HDMI-A-1|HDMI-A-1|1.0|false|"),
    ] {
        assert_eq!(rendered_text(&module, monitor), expected);
    }
}

#[test]
fn test_rhai_render_falls_back_to_an_empty_flex() {
    for source in [
        "fn other() {}",
        r#"fn render(monitor) { throw "boom"; }"#,
        "fn render(monitor) { 42 }",
    ] {
        let module = init_module("fallback", source);
        let node = module.render_on(&MonitorId::new("DP-1"));
        assert_eq!(node.tag(), NodeTag::Flex, "{source}");
        assert!(
            node.children().is_empty() && node.class_names().is_none(),
            "{source}"
        );
    }
}

const CALL_SOURCE: &str = r#"
    let received = "none";
    fn remember(ctx, value) { received = `${ctx.event} ${ctx.monitor} ${value}`; }
    fn plain(ctx) { received = "plain"; }
    fn no_parameters() { received = "never"; }
    fn fail(ctx) { throw "broken call"; }
    fn render(monitor) { ui.text(received) }
"#;

fn click(monitor: &str, bound: &[ScriptValue]) -> ScriptArgs {
    ScriptArgs::new(ScriptCtx::click(Some(&MonitorId::new(monitor))), bound)
}

#[test]
fn test_rhai_call_function_passes_the_context_first_and_the_bound_values_after_it() {
    let mut module = init_module("calls", CALL_SOURCE);
    let bound = [ScriptValue::Text("extra".to_owned())];
    module
        .call_function_with_args(&FunctionName::new("remember"), &click("DP-1", &bound))
        .unwrap();
    assert_eq!(rendered_text(&module, "DP-1"), "click DP-1 extra");
    module.call_function(&FunctionName::new("plain")).unwrap();
    assert_eq!(rendered_text(&module, "DP-1"), "plain");
}

#[test]
fn test_rhai_call_function_ignores_an_undefined_function() {
    let mut module = init_module("calls", CALL_SOURCE);
    let missing = FunctionName::new("missing");
    assert!(
        module
            .call_function_with_args(&missing, &click("DP-1", &[]))
            .is_ok()
    );
    assert!(module.call_function(&missing).is_ok());
}

#[test]
fn test_rhai_call_function_reports_a_failing_function() {
    let mut module = init_module("calls", CALL_SOURCE);
    let message = call_error(&mut module, "fail", &click("DP-1", &[]));
    assert!(message.contains("broken call"), "{message}");
}

#[test]
fn test_rhai_a_function_defined_for_another_number_of_parameters_is_reported_not_ignored() {
    let mut module = init_module("calls", CALL_SOURCE);
    let message = call_error(&mut module, "no_parameters", &click("DP-1", &[]));
    assert!(message.contains("no_parameters"), "{message}");
    assert!(message.contains("event context first"), "{message}");
    // One bound value more than `plain` declares is the same mistake.
    let bound = [ScriptValue::Integer(1)];
    let message = call_error(&mut module, "plain", &click("DP-1", &bound));
    assert!(message.contains("event context first"), "{message}");
    assert_eq!(rendered_text(&module, "DP-1"), "none");
}

#[test]
fn test_rhai_a_failing_init_fails_the_load() {
    let mut module = RhaiModule::new(
        "failing_init".into(),
        r#"fn init() { throw "boom"; } fn render(monitor) { ui.text("x") }"#,
    )
    .unwrap();
    let config = ModuleConfig::new("failing_init".into(), ModuleOptions::default());
    let error = module
        .init_in_main_bar(&config, &Config::default())
        .unwrap_err();
    assert!(error.to_string().contains("boom"), "{error}");
}

#[test]
fn test_rhai_config_holds_the_root_settings_and_the_module_options() {
    let mut module = RhaiModule::new(
        "configured".into(),
        r#"fn render(monitor) { ui.text(`${config.root.name}|${config.root.height}|${config["module"].label}|${config.options.label}|${cranky.config["module"].label}`) }"#,
    )
    .unwrap();
    let options = std::collections::HashMap::from([(
        "label".to_string(),
        DynamicValue::String("hi".to_string()),
    )]);
    let full_config = Config::default().with_bars(BarsConfig::new(vec![
        BarConfig::default().with_size(BarSize::Pixels(42)),
    ]));
    let config = ModuleConfig::new("configured".into(), ModuleOptions::new(options));
    module.init_in_main_bar(&config, &full_config).unwrap();
    assert_eq!(rendered_text(&module, "DP-1"), "bar|42|hi|hi|hi");
}

#[test]
fn test_rhai_monitor_without_a_name_is_named_after_its_id() {
    let mut module = init_module(
        "unnamed",
        r"fn render(monitor) { ui.text(`${monitor.name}|${type_of(monitor.special_workspace_id)}`) }",
    );
    module.cached_monitors = vec![
        cranky_primitives::ScriptMonitorInfo::from_id(&MonitorId::new("DP-3"))
            .with_name(String::new()),
    ];
    assert_eq!(rendered_text(&module, "DP-3"), "DP-3|()");
}

const SCROLL_SOURCE: &str = r#"
    let received = "none";
    fn on_scroll(ctx) { received = `${ctx.event} ${ctx.monitor} ${ctx.axis} ${ctx.amount}`; }
    fn render(monitor) { ui.text(received) }
"#;

#[test]
fn test_rhai_the_context_carries_the_scroll_fields() {
    let mut module = init_module("scroll", SCROLL_SOURCE);
    let ctx = ScriptCtx::scroll(&MonitorId::new("DP-1"), "vertical", -15.0);
    module
        .call_function_with_args(&FunctionName::new("on_scroll"), &ScriptArgs::new(ctx, &[]))
        .unwrap();
    assert_eq!(rendered_text(&module, "DP-1"), "scroll DP-1 vertical -15.0");
}

#[test]
fn test_rhai_a_bound_integer_arrives_as_an_integer_and_a_float_as_a_float() {
    let source = r#"
        let received = "none";
        fn bound(ctx, whole, fraction, list) { received = `${type_of(whole)} ${type_of(fraction)} ${type_of(list[0])}`; }
        fn render(monitor) { ui.text(received) }
    "#;
    let mut module = init_module("bound_types", source);
    let bound = [
        ScriptValue::Integer(2),
        ScriptValue::Number(ScriptNumber::new(2.5).unwrap()),
        ScriptValue::List(vec![ScriptValue::Integer(7)]),
    ];
    let args = click("DP-1", &bound);
    module
        .call_function_with_args(&FunctionName::new("bound"), &args)
        .unwrap();
    assert_eq!(rendered_text(&module, "DP-1"), "i64 f64 i64");
}
