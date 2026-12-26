//! Tests of the built-in brightness module, run against the Lua and the Rhai script so the two
//! stay mirrored.

use super::tests::{collect_texts, render_on};
use super::vertical_bar_helper_tests::{init_in_bar, init_worded, render_in_bar, vertical_bar};
use cranky_config::domain::{Config, Remarks};
use cranky_events::core::PointerButton;
use cranky_events::signals::SignalHub;
use cranky_events::state::brightness::{
    BrightnessChange, BrightnessRequest, BrightnessState, MonitorBrightness,
};
use cranky_module_runtime::ports::{AnyModulePort, BarView, ScriptArgs, ScriptCtx};
use cranky_primitives::{BarName, DynamicValue, Edge, FunctionName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::{NodeTag, ScriptCall, ScriptValue, UiAction, VNode, VNodeKind};
use std::collections::{BTreeMap, HashMap};

const ENGINES: [&str; 2] = ["lua", "rhai"];

fn top_bar() -> BarView {
    BarView::new(BarName::new("top").unwrap(), Edge::Top, 30)
}

/// A hub whose brightness is `monitors`, each as (output, percent).
fn hub_with(monitors: &[(&str, u8)]) -> SignalHub {
    let map: BTreeMap<String, MonitorBrightness> = monitors
        .iter()
        .map(|(name, percent)| {
            let device = format!("{name}_bl");
            (
                (*name).to_string(),
                MonitorBrightness::new(*percent, device),
            )
        })
        .collect();
    let hub = SignalHub::new(Config::default());
    hub.brightness_tx().send(BrightnessState::new(map)).unwrap();
    hub
}

/// The module of `engine` in `bar`, refreshed from `hub`.
fn build_module_with(
    (engine, options): (&str, ModuleOptions),
    hub: &SignalHub,
    bar: &BarView,
) -> Box<dyn AnyModulePort> {
    let mut module = init_in_bar(("brightness", engine), options, bar);
    let signals = module.subscriptions().to_vec();
    module.refresh(hub, &signals);
    module
}

fn build_module(engine: &str, hub: &SignalHub, bar: &BarView) -> Box<dyn AnyModulePort> {
    build_module_with((engine, ModuleOptions::default()), hub, bar)
}

fn render(engine: &str, hub: &SignalHub, bar: &BarView) -> VNode {
    render_in_bar(build_module(engine, hub, bar).as_ref(), bar)
}

fn texts(tree: &VNode) -> Vec<String> {
    let mut texts = Vec::new();
    collect_texts(tree, &mut texts);
    texts
}

/// The tag, classes and texts of `tree` and of everything under it, tooltip and popup included,
/// ignoring the ids the nodes are given on every render.
fn shape(tree: &VNode) -> String {
    let kids: Vec<_> = tree.children().iter().map(shape).collect();
    let tooltip = tree.tooltip().map(shape);
    let popup = tree.popup().map(|popup| shape(popup.content()));
    format!(
        "{:?}.{:?}.{kids:?}.{tooltip:?}.{popup:?}.{:?}",
        tree.tag(),
        tree.class_names(),
        texts(tree)
    )
}

/// The function a `button` click on `tree` calls, when it calls one.
fn click_call(tree: &VNode, button: PointerButton) -> Option<String> {
    match tree.on_click()?.get(button)? {
        UiAction::ScriptCall(call) => Some(describe(call)),
        _ => None,
    }
}

/// A call as its function name, followed by `:` and the text values bound to it, if any.
fn describe(call: &ScriptCall) -> String {
    let bound: Vec<&str> = call
        .bound()
        .iter()
        .filter_map(|value| match value {
            ScriptValue::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    if bound.is_empty() {
        return call.function().as_str().to_string();
    }
    format!("{}:{}", call.function(), bound.join(","))
}

/// A bound text argument.
fn bound(name: &str) -> ScriptValue {
    ScriptValue::Text(name.to_string())
}

/// The changes `module` queued so far, each as its monitor and change.
fn queued(module: &mut dyn AnyModulePort) -> Vec<(String, BrightnessChange)> {
    module
        .take_brightness_requests()
        .iter()
        .map(|request: &BrightnessRequest| (request.monitor().to_string(), request.change()))
        .collect()
}

#[test]
fn test_the_bar_shows_the_icon_for_the_third_the_level_is_in_and_the_level() {
    for engine in ENGINES {
        for (percent, icon) in [
            (0, "󰃞"),
            (33, "󰃞"),
            (34, "󰃟"),
            (66, "󰃟"),
            (67, "󰃠"),
            (100, "󰃠"),
        ] {
            let tree = render(engine, &hub_with(&[("DP-1", percent)]), &top_bar());
            assert_eq!(
                texts(&tree),
                [icon.to_string(), percent.to_string()],
                "{engine}"
            );
        }
    }
}

#[test]
fn test_a_monitor_without_a_backlight_renders_an_empty_container() {
    let hubs = [
        hub_with(&[("eDP-1", 50)]),
        SignalHub::new(Config::default()),
    ];
    for hub in &hubs {
        for engine in ENGINES {
            let tree = render(engine, hub, &top_bar());
            assert!(tree.children().is_empty(), "{engine}");
            assert!(tree.on_click().is_none(), "{engine}");
        }
        let lua = render("lua", hub, &top_bar());
        assert_eq!(shape(&lua), shape(&render("rhai", hub, &top_bar())));
    }
}

#[test]
fn test_show_percentage_off_leaves_only_the_icon() {
    let off = ModuleOptions::new(HashMap::from([(
        "show_percentage".to_string(),
        DynamicValue::Bool(false),
    )]));
    for engine in ENGINES {
        let hub = hub_with(&[("DP-1", 70)]);
        let module = build_module_with((engine, off.clone()), &hub, &top_bar());
        let tree = render_in_bar(module.as_ref(), &top_bar());
        assert_eq!(texts(&tree), ["󰃠"], "{engine}");
    }
}

#[test]
fn test_a_vertical_bar_shows_the_level_under_the_plate_and_in_its_tooltip() {
    for engine in ENGINES {
        let hub = hub_with(&[("DP-1", 70)]);
        let tree = render(engine, &hub, &vertical_bar(Edge::Right));
        assert_eq!(texts(&tree), ["󰃠", "70"], "{engine}");
        assert_eq!(
            texts(tree.tooltip().expect("a tooltip")),
            ["brightness 70%. squint less."],
            "{engine}"
        );
    }
}

#[test]
fn test_the_tooltip_leaves_the_remark_out_while_remarks_are_off() {
    let bar = vertical_bar(Edge::Left);
    for engine in ENGINES {
        for (remarks, expected) in [
            (Remarks::Shown, "brightness 70%. squint less."),
            (Remarks::Hidden, "brightness 70%."),
        ] {
            let hub = hub_with(&[("DP-1", 70)]);
            let mut module = init_worded(("brightness", engine), remarks);
            let signals = module.subscriptions().to_vec();
            module.refresh(&hub, &signals);
            let tree = render_in_bar(module.as_ref(), &bar);
            let tooltip = tree.tooltip().expect("a tooltip");
            assert_eq!(texts(tooltip), [expected], "{engine}");
        }
    }
}

#[test]
fn test_left_click_opens_the_popup_and_middle_and_right_do_nothing() {
    for engine in ENGINES {
        let tree = render(engine, &hub_with(&[("DP-1", 70)]), &top_bar());
        let call = |button| click_call(&tree, button);
        assert_eq!(
            call(PointerButton::Left).as_deref(),
            Some("toggle_popup"),
            "{engine}"
        );
        assert_eq!(call(PointerButton::Middle), None, "{engine}");
        assert_eq!(call(PointerButton::Right), None, "{engine}");
    }
}

#[test]
fn test_the_item_has_no_step_areas_and_keeps_the_step_functions() {
    for engine in ENGINES {
        let hub = hub_with(&[("DP-1", 70)]);
        let mut module = build_module(engine, &hub, &top_bar());
        let tree = render_in_bar(module.as_ref(), &top_bar());
        for child in tree.children() {
            assert!(child.on_click().is_none(), "{engine}");
        }
        for function in ["step_down", "step_up"] {
            module
                .call_function_with_args(&FunctionName::new(function), &click_on("DP-1"))
                .unwrap();
        }
        let expected = [step_of("DP-1", -5), step_of("DP-1", 5)];
        assert_eq!(queued(module.as_mut()), expected, "{engine}");
    }
}

#[test]
fn test_stepping_asks_the_clicked_monitor_to_move_by_the_step() {
    for engine in ENGINES {
        let mut module = build_module(engine, &hub_with(&[("DP-1", 70)]), &top_bar());
        let call = |module: &mut dyn AnyModulePort, name: &str| {
            module
                .call_function_with_args(&FunctionName::new(name), &click_on("DP-1"))
                .unwrap();
        };
        call(module.as_mut(), "step_up");
        call(module.as_mut(), "step_down");
        assert_eq!(
            queued(module.as_mut()),
            [
                ("DP-1".to_string(), BrightnessChange::Step(5)),
                ("DP-1".to_string(), BrightnessChange::Step(-5)),
            ],
            "{engine}"
        );
        assert!(
            queued(module.as_mut()).is_empty(),
            "taking empties the queue: {engine}"
        );
    }
}

/// Scrolls `module` over `DP-1`, as the runtime calls the handler.
fn scroll(module: &mut dyn AnyModulePort, monitor: &str, (axis, amount): (&str, f64)) {
    let args = ScriptArgs::new(
        ScriptCtx::scroll(&MonitorId::new(monitor), axis, amount),
        &[],
    );
    module
        .call_function_with_args(&FunctionName::new("scrolled"), &args)
        .unwrap();
}

/// A click on `monitor`, as the runtime calls a handler.
fn click_on(monitor: &str) -> ScriptArgs {
    ScriptArgs::new(ScriptCtx::click(Some(&MonitorId::new(monitor))), &[])
}

fn step_of(monitor: &str, delta: i64) -> (String, BrightnessChange) {
    (monitor.to_string(), BrightnessChange::Step(delta))
}

#[test]
fn test_the_item_calls_scrolled_on_scroll() {
    for engine in ENGINES {
        let tree = render(engine, &hub_with(&[("DP-1", 70)]), &top_bar());
        let call = match tree.on_scroll() {
            Some(UiAction::ScriptCall(name)) => Some(describe(name)),
            _ => None,
        };
        assert_eq!(call.as_deref(), Some("scrolled"), "{engine}");
    }
}

#[test]
fn test_scrolling_up_raises_and_down_lowers_by_the_step_a_notch_at_a_time() {
    for engine in ENGINES {
        let mut module = build_module(engine, &hub_with(&[("DP-1", 70)]), &top_bar());
        scroll(module.as_mut(), "DP-1", ("vertical", -15.0));
        scroll(module.as_mut(), "DP-1", ("vertical", 15.0));
        assert_eq!(
            queued(module.as_mut()),
            [step_of("DP-1", 5), step_of("DP-1", -5)],
            "{engine}"
        );
    }
}

#[test]
fn test_scrolling_less_than_a_notch_adds_up_and_the_remainder_carries() {
    for engine in ENGINES {
        let mut module = build_module(engine, &hub_with(&[("DP-1", 70)]), &top_bar());
        scroll(module.as_mut(), "DP-1", ("vertical", -6.0));
        scroll(module.as_mut(), "DP-1", ("vertical", -6.0));
        assert!(queued(module.as_mut()).is_empty(), "{engine}");
        scroll(module.as_mut(), "DP-1", ("vertical", -6.0));
        assert_eq!(queued(module.as_mut()), [step_of("DP-1", 5)], "{engine}");
        scroll(module.as_mut(), "DP-1", ("vertical", -12.0));
        assert_eq!(queued(module.as_mut()), [step_of("DP-1", 5)], "{engine}");
        scroll(module.as_mut(), "DP-1", ("vertical", -45.0));
        assert_eq!(queued(module.as_mut()).len(), 3, "{engine}");
    }
}

#[test]
fn test_turning_back_drops_what_was_left_over() {
    for engine in ENGINES {
        let mut module = build_module(engine, &hub_with(&[("DP-1", 70)]), &top_bar());
        scroll(module.as_mut(), "DP-1", ("vertical", -10.0));
        scroll(module.as_mut(), "DP-1", ("vertical", 10.0));
        assert!(queued(module.as_mut()).is_empty(), "{engine}");
        scroll(module.as_mut(), "DP-1", ("vertical", 5.0));
        assert_eq!(queued(module.as_mut()), [step_of("DP-1", -5)], "{engine}");
    }
}

#[test]
fn test_horizontal_scrolling_to_the_right_is_brighter_and_shares_the_sum() {
    for engine in ENGINES {
        let mut module = build_module(engine, &hub_with(&[("DP-1", 70)]), &top_bar());
        scroll(module.as_mut(), "DP-1", ("horizontal", 15.0));
        scroll(module.as_mut(), "DP-1", ("horizontal", -15.0));
        scroll(module.as_mut(), "DP-1", ("horizontal", 8.0));
        scroll(module.as_mut(), "DP-1", ("vertical", -7.0));
        assert_eq!(
            queued(module.as_mut()),
            [step_of("DP-1", 5), step_of("DP-1", -5), step_of("DP-1", 5)],
            "{engine}"
        );
    }
}

#[test]
fn test_each_monitor_scrolls_on_its_own_and_the_step_option_applies() {
    let custom = ModuleOptions::new(HashMap::from([(
        "step".to_string(),
        DynamicValue::Number(10.0),
    )]));
    for engine in ENGINES {
        let hub = hub_with(&[("DP-1", 70), ("eDP-1", 30)]);
        let mut module = build_module_with((engine, custom.clone()), &hub, &top_bar());
        scroll(module.as_mut(), "DP-1", ("vertical", -10.0));
        scroll(module.as_mut(), "eDP-1", ("vertical", -10.0));
        assert!(queued(module.as_mut()).is_empty(), "{engine}");
        scroll(module.as_mut(), "eDP-1", ("vertical", -5.0));
        assert_eq!(queued(module.as_mut()), [step_of("eDP-1", 10)], "{engine}");
    }
}

#[test]
fn test_an_unknown_axis_is_ignored() {
    for engine in ENGINES {
        let mut module = build_module(engine, &hub_with(&[("DP-1", 70)]), &top_bar());
        scroll(module.as_mut(), "DP-1", ("diagonal", 30.0));
        assert!(queued(module.as_mut()).is_empty(), "{engine}");
    }
}

#[test]
fn test_the_step_is_a_module_option() {
    let custom = ModuleOptions::new(HashMap::from([(
        "step".to_string(),
        DynamicValue::Number(10.0),
    )]));
    for engine in ENGINES {
        let hub = hub_with(&[("DP-1", 70)]);
        let mut module = build_module_with((engine, custom.clone()), &hub, &top_bar());
        module
            .call_function_with_args(&FunctionName::new("step_down"), &click_on("DP-1"))
            .unwrap();
        assert_eq!(
            queued(module.as_mut()),
            [("DP-1".to_string(), BrightnessChange::Step(-10))],
            "{engine}"
        );
    }
}

/// Initialises the module of `engine` with `step` as its option, returning what it logged and the
/// step a `step_down` click then asks for.
fn step_after_option(
    engine: &str,
    step: DynamicValue,
) -> (String, Vec<(String, BrightnessChange)>) {
    let custom = ModuleOptions::new(HashMap::from([("step".to_string(), step)]));
    let hub = hub_with(&[("DP-1", 70)]);
    let mut module = None;
    let logs = cranky_test_utils::capture_logs(|| {
        module = Some(build_module_with((engine, custom), &hub, &top_bar()));
    });
    let mut module = module.unwrap();
    module
        .call_function_with_args(&FunctionName::new("step_down"), &click_on("DP-1"))
        .unwrap();
    (logs, queued(module.as_mut()))
}

#[test]
fn test_a_step_that_is_not_a_number_from_above_0_to_100_keeps_the_default_and_warns() {
    let rejected = [
        DynamicValue::String("10".to_string()),
        DynamicValue::Bool(true),
        DynamicValue::Array(vec![DynamicValue::Number(10.0)]),
        DynamicValue::Map(HashMap::new()),
        DynamicValue::Number(0.0),
        DynamicValue::Number(-5.0),
        DynamicValue::Number(100.5),
        DynamicValue::Number(f64::NAN),
        DynamicValue::Number(f64::INFINITY),
    ];
    for engine in ENGINES {
        for value in &rejected {
            let (logs, requests) = step_after_option(engine, value.clone());
            assert!(logs.contains("option step"), "{engine} {value:?}: {logs}");
            assert_eq!(requests, [step_of("DP-1", -5)], "{engine} {value:?}");
        }
    }
}

#[test]
fn test_a_step_at_the_edges_of_the_range_is_accepted_without_a_warning() {
    for engine in ENGINES {
        for step in [1_i32, 100] {
            let value = DynamicValue::Number(f64::from(step));
            let (logs, requests) = step_after_option(engine, value);
            assert!(!logs.contains("WARN"), "{engine} {step}: {logs}");
            assert_eq!(
                requests,
                [step_of("DP-1", -i64::from(step))],
                "{engine} {step}"
            );
        }
    }
}

/// Calls `toggle_popup` of `module` as a click on `DP-1`.
fn toggle_on_dp1(module: &mut dyn AnyModulePort) {
    module
        .call_function_with_args(&FunctionName::new("toggle_popup"), &click_on("DP-1"))
        .unwrap();
}

/// The popup of `module` on `DP-1` after calling `function`, if it has one.
fn popup_after(module: &mut dyn AnyModulePort, function: &str) -> Option<VNode> {
    module
        .call_function_with_args(&FunctionName::new(function), &click_on("DP-1"))
        .unwrap();
    let tree = render_in_bar(module, &top_bar());
    tree.popup().map(|popup| popup.content().clone())
}

#[test]
fn test_a_click_toggles_a_popup_listing_every_monitor_with_a_backlight() {
    for engine in ENGINES {
        let hub = hub_with(&[("eDP-1", 30), ("DP-1", 70)]);
        let mut module = build_module(engine, &hub, &top_bar());
        assert!(render_in_bar(module.as_ref(), &top_bar()).popup().is_none());

        let open = popup_after(module.as_mut(), "toggle_popup").expect("the popup opens");
        assert_eq!(
            texts(&open),
            ["DP-1", "-", "+", "70", "eDP-1", "-", "+", "30"],
            "{engine}"
        );

        assert!(
            popup_after(module.as_mut(), "on_popup_dismiss").is_none(),
            "{engine}"
        );
        assert!(popup_after(module.as_mut(), "toggle_popup").is_some());
        assert!(popup_after(module.as_mut(), "toggle_popup").is_none());
    }
}

#[test]
fn test_the_popup_buttons_step_the_monitor_they_are_bound_to() {
    for engine in ENGINES {
        let hub = hub_with(&[("eDP-1", 30), ("DP-1", 70)]);
        let mut module = build_module(engine, &hub, &top_bar());
        for (function, name) in [
            ("popup_up", "eDP-1"),
            ("popup_down", "DP-1"),
            ("popup_up", "DP-1"),
            ("popup_up", "HDMI-A-5"),
        ] {
            let args = ScriptArgs::new(
                ScriptCtx::click(Some(&MonitorId::new("DP-1"))),
                &[bound(name)],
            );
            let called = module.call_function_with_args(&FunctionName::new(function), &args);
            assert!(called.is_ok(), "{engine} {function}");
        }
        let expected = [
            ("eDP-1".to_string(), BrightnessChange::Step(5)),
            ("DP-1".to_string(), BrightnessChange::Step(-5)),
            ("DP-1".to_string(), BrightnessChange::Step(5)),
            ("HDMI-A-5".to_string(), BrightnessChange::Step(5)),
        ];
        assert_eq!(queued(module.as_mut()), expected, "{engine}");
    }
}

#[test]
fn test_the_popup_lists_every_monitor_with_no_limit_of_rows() {
    for engine in ENGINES {
        let hub = hub_with(&[
            ("A", 1),
            ("B", 2),
            ("C", 3),
            ("D", 4),
            ("E", 5),
            ("DP-1", 6),
        ]);
        let mut module = build_module(engine, &hub, &top_bar());
        assert_eq!(popup_sliders(module.as_mut()).len(), 6, "{engine}");
    }
}

/// The cells of each row of the popup, which lays every row in one grid.
fn rows(popup: &VNode) -> impl Iterator<Item = &[VNode]> {
    popup.children().chunks(5)
}

/// What each cell of each popup row calls on a left click, as `describe` writes it.
fn row_calls(popup: &VNode) -> Vec<Vec<Option<String>>> {
    rows(popup)
        .map(|row| {
            row.iter()
                .map(|cell| click_call(cell, PointerButton::Left))
                .collect()
        })
        .collect()
}

#[test]
fn test_the_popup_buttons_call_one_function_bound_to_the_name_of_their_row() {
    for engine in ENGINES {
        let hub = hub_with(&[("eDP-1", 30), ("DP-1", 70)]);
        let mut module = build_module(engine, &hub, &top_bar());
        let open = popup_after(module.as_mut(), "toggle_popup").unwrap();
        let some = |name: &str| Some(name.to_string());
        let row = |name: &str| {
            vec![
                None,
                some(&format!("popup_down:{name}")),
                None,
                some(&format!("popup_up:{name}")),
                None,
            ]
        };
        assert_eq!(row_calls(&open), [row("DP-1"), row("eDP-1")], "{engine}");
    }
}

#[test]
fn test_lua_and_rhai_render_the_same_tree_closed_and_open() {
    let hubs = [
        hub_with(&[("DP-1", 70)]),
        hub_with(&[("eDP-1", 30), ("DP-1", 5)]),
        SignalHub::new(Config::default()),
    ];
    for hub in &hubs {
        for bar in [top_bar(), vertical_bar(Edge::Left)] {
            let mut lua = build_module("lua", hub, &bar);
            let mut rhai = build_module("rhai", hub, &bar);
            assert_eq!(
                shape(&render_in_bar(lua.as_ref(), &bar)),
                shape(&render_in_bar(rhai.as_ref(), &bar))
            );
            toggle_on_dp1(lua.as_mut());
            toggle_on_dp1(rhai.as_mut());
            assert_eq!(
                shape(&render_in_bar(lua.as_ref(), &bar)),
                shape(&render_in_bar(rhai.as_ref(), &bar))
            );
        }
    }
}

/// The slider of each popup row of `module`, opened on `DP-1`.
fn popup_sliders(module: &mut dyn AnyModulePort) -> Vec<VNode> {
    let open = popup_after(module, "toggle_popup").unwrap();
    open.children()
        .iter()
        .filter(|cell| cell.tag() == NodeTag::Slider)
        .cloned()
        .collect()
}

/// What a popup slider shows and calls: its fraction, its range as (min, max, step) and the
/// function it calls on a change.
fn slider_summary(node: &VNode, engine: &str) -> (f32, (f32, f32, f32), String) {
    let VNodeKind::Progress {
        value,
        slider: Some(spec),
        ..
    } = node.kind()
    else {
        panic!("{engine}: not a slider: {node:?}");
    };
    let range = spec.range();
    let Some(UiAction::ScriptCall(call)) = spec.on_change() else {
        panic!("{engine}: no script call on a change");
    };
    (
        value.value(),
        (range.min(), range.max(), range.step()),
        describe(call),
    )
}

#[test]
fn test_each_popup_row_has_a_slider_of_its_percent_calling_one_function_bound_to_its_monitor() {
    for engine in ENGINES {
        let hub = hub_with(&[("eDP-1", 30), ("DP-1", 70)]);
        let mut module = build_module(engine, &hub, &top_bar());
        let sliders = popup_sliders(module.as_mut());
        let summary: Vec<_> = sliders
            .iter()
            .map(|node| slider_summary(node, engine))
            .collect();
        // The value is a fraction of the range: (70 - 1) / 99 and (30 - 1) / 99.
        let fractions: Vec<_> = summary.iter().map(|(fraction, ..)| *fraction).collect();
        let expected = [69.0_f32 / 99.0, 29.0 / 99.0];
        assert_eq!(fractions.len(), 2, "{engine}");
        for (fraction, wanted) in fractions.iter().zip(expected) {
            assert!((fraction - wanted).abs() < 1e-4, "{engine} {fractions:?}");
        }
        for (_, range, _) in &summary {
            assert_eq!(*range, (1.0, 100.0, 1.0), "{engine}");
        }
        let calls: Vec<_> = summary.iter().map(|(.., call)| call.as_str()).collect();
        assert_eq!(
            calls,
            ["popup_slider:DP-1", "popup_slider:eDP-1"],
            "{engine}"
        );
    }
}

/// Calls the popup slider function bound to `name` as the runtime does, for `value` and `phase`.
fn drag_row(module: &mut dyn AnyModulePort, name: &str, (value, phase): (f64, &str)) -> bool {
    let ctx = ScriptCtx::slider(&MonitorId::new("DP-1"), value, phase);
    let args = ScriptArgs::new(ctx, &[bound(name)]);
    let result = module.call_function_with_args(&FunctionName::new("popup_slider"), &args);
    result.is_ok()
}

#[test]
fn test_dragging_a_row_slider_sets_its_own_monitor_on_every_phase() {
    for engine in ENGINES {
        let hub = hub_with(&[("eDP-1", 30), ("DP-1", 70)]);
        let mut module = build_module(engine, &hub, &top_bar());
        for (name, change) in [
            ("eDP-1", (42.0, "drag")),
            ("DP-1", (9.0, "end")),
            ("DP-1", (10.0, "scroll")),
            ("HDMI-A-5", (50.0, "drag")),
        ] {
            assert!(drag_row(module.as_mut(), name, change), "{engine} {name}");
        }
        let set = |monitor: &str, percent| (monitor.to_string(), BrightnessChange::Set(percent));
        let expected = [
            set("eDP-1", 42),
            set("DP-1", 9),
            set("DP-1", 10),
            set("HDMI-A-5", 50),
        ];
        assert_eq!(queued(module.as_mut()), expected, "{engine}");
    }
}

#[test]
fn test_the_popup_opens_and_closes_per_monitor_lua_and_rhai() {
    for engine in ENGINES {
        let hub = hub_with(&[("DP-1", 70), ("DP-2", 40)]);
        let mut module = build_module(engine, &hub, &top_bar());
        let click = |module: &mut dyn AnyModulePort, function: &str, monitor: &str| {
            module
                .call_function_with_args(&FunctionName::new(function), &click_on(monitor))
                .unwrap();
        };
        let open_on = |module: &dyn AnyModulePort, monitor: &str| {
            render_on(module, monitor).popup().is_some()
        };

        click(module.as_mut(), "toggle_popup", "DP-1");
        assert!(open_on(module.as_ref(), "DP-1"), "{engine}");
        assert!(!open_on(module.as_ref(), "DP-2"), "{engine}");

        click(module.as_mut(), "toggle_popup", "DP-2");
        click(module.as_mut(), "on_popup_dismiss", "DP-1");
        assert!(!open_on(module.as_ref(), "DP-1"), "{engine}");
        assert!(open_on(module.as_ref(), "DP-2"), "{engine}");

        click(module.as_mut(), "toggle_popup", "DP-2");
        assert!(!open_on(module.as_ref(), "DP-2"), "{engine}");
    }
}
