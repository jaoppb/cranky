//! Tests of the built-in battery module, run against the Lua and the Rhai script so the two stay
//! mirrored.

use super::tests::{collect_texts, render_on};
use super::vertical_bar_helper_tests::{init_in_bar, init_worded, render_in_bar, vertical_bar};
use cranky_config::domain::{Config, Remarks};
use cranky_events::signals::SignalHub;
use cranky_events::state::battery::{BatteryDevice, BatteryReading, BatteryState, ChargeState};
use cranky_module_runtime::ports::{AnyModulePort, BarView, ScriptArgs, ScriptCtx};
use cranky_primitives::{BarName, DynamicValue, Edge, FunctionName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::VNode;
use std::collections::HashMap;

const ENGINES: [&str; 2] = ["lua", "rhai"];

fn top_bar() -> BarView {
    BarView::new(BarName::new("top").unwrap(), Edge::Top, 30)
}

/// A battery at `percentage` percent in `state`, with every other reading known.
fn reading(percentage: f64, state: ChargeState) -> BatteryReading {
    BatteryReading::new(percentage, state)
        .with_times(Some(5_400), Some(1_800))
        .with_power(7.46, Some(88.0))
}

/// A hub whose battery state is one battery at `percentage` percent in `state`.
fn hub_with(percentage: f64, state: ChargeState) -> SignalHub {
    let device = BatteryDevice::new("battery_BAT0", reading(percentage, state));
    let hub = SignalHub::new(Config::default());
    let state = BatteryState::new(reading(percentage, state), vec![device]);
    hub.battery_tx().send(state).unwrap();
    hub
}

/// A hub with two batteries, `BAT0` at 90 % discharging and `BAT1` at 30 % charging.
fn hub_with_two_batteries() -> SignalHub {
    let devices = vec![
        BatteryDevice::new("battery_BAT0", reading(90.0, ChargeState::Discharging)),
        BatteryDevice::new("battery_BAT1", reading(30.0, ChargeState::Charging)),
    ];
    let hub = SignalHub::new(Config::default());
    let state = BatteryState::new(reading(60.0, ChargeState::Discharging), devices);
    hub.battery_tx().send(state).unwrap();
    hub
}

fn options(entries: &[(&str, f64)]) -> ModuleOptions {
    let map: HashMap<String, DynamicValue> = entries
        .iter()
        .map(|(key, value)| ((*key).to_string(), DynamicValue::Number(*value)))
        .collect();
    ModuleOptions::new(map)
}

/// The battery module of `engine` in `bar`, refreshed from `hub`.
fn build_module(engine: &str, hub: &SignalHub, bar: &BarView) -> Box<dyn AnyModulePort> {
    build_module_with((engine, ModuleOptions::default()), hub, bar)
}

fn build_module_with(
    (engine, options): (&str, ModuleOptions),
    hub: &SignalHub,
    bar: &BarView,
) -> Box<dyn AnyModulePort> {
    let mut module = init_in_bar(("battery", engine), options, bar);
    let signals = module.subscriptions().to_vec();
    module.refresh(hub, &signals);
    module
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

/// The class names of the item, which carries the level.
fn item_class(tree: &VNode) -> String {
    format!("{:?}", tree.class_names())
}

#[test]
fn test_a_horizontal_bar_shows_the_icon_for_the_charge_and_the_level() {
    for engine in ENGINES {
        let discharging = render(
            engine,
            &hub_with(73.0, ChargeState::Discharging),
            &top_bar(),
        );
        assert_eq!(texts(&discharging), ["󰂁", "73"], "{engine}");
        let empty = render(engine, &hub_with(0.0, ChargeState::Discharging), &top_bar());
        assert_eq!(texts(&empty), ["󰁺", "0"], "{engine}");
        let full = render(engine, &hub_with(100.0, ChargeState::Full), &top_bar());
        assert_eq!(texts(&full), ["󰁹", "100"], "{engine}");
    }
}

/// An exact tie rounds to the even percent, as printf does, the same in both engines.
#[test]
fn test_a_percentage_on_a_tie_rounds_to_even_in_lua_and_rhai() {
    for engine in ENGINES {
        for (percentage, shown) in [(62.5, "62"), (63.5, "64")] {
            let hub = hub_with(percentage, ChargeState::Discharging);
            let tree = render(engine, &hub, &top_bar());
            assert_eq!(
                texts(&tree).last().map(String::as_str),
                Some(shown),
                "{engine}"
            );
        }
    }
}

#[test]
fn test_a_charging_battery_shows_the_bolt_icon() {
    for engine in ENGINES {
        let tree = render(engine, &hub_with(40.0, ChargeState::Charging), &top_bar());
        assert_eq!(texts(&tree), ["󰂄", "40"], "{engine}");
    }
}

#[test]
fn test_the_charge_picks_the_normal_low_or_critical_class() {
    for engine in ENGINES {
        for (percentage, class) in [(55.0, "normal"), (20.0, "warning"), (10.0, "critical")] {
            let hub = hub_with(percentage, ChargeState::Discharging);
            let tree = render(engine, &hub, &top_bar());
            assert!(item_class(&tree).contains(class), "{engine} {percentage}");
        }
        let above = hub_with(21.0, ChargeState::Discharging);
        assert!(item_class(&render(engine, &above, &top_bar())).contains("normal"));
    }
}

#[test]
fn test_charging_overrides_low_and_critical() {
    for engine in ENGINES {
        let hub = hub_with(5.0, ChargeState::Charging);
        let tree = render(engine, &hub, &top_bar());
        assert!(item_class(&tree).contains("charging"), "{engine}");
    }
}

#[test]
fn test_the_thresholds_are_module_options() {
    for engine in ENGINES {
        let hub = hub_with(40.0, ChargeState::Discharging);
        let custom = options(&[("low", 50.0), ("critical", 45.0)]);
        let tree = render_in_bar(
            build_module_with((engine, custom), &hub, &top_bar()).as_ref(),
            &top_bar(),
        );
        assert!(item_class(&tree).contains("critical"), "{engine}");
        let custom = options(&[("low", 50.0)]);
        let tree = render_in_bar(
            build_module_with((engine, custom), &hub, &top_bar()).as_ref(),
            &top_bar(),
        );
        assert!(item_class(&tree).contains("warning"), "{engine}");
    }
}

/// The options `entries`, each a name and its value.
fn mixed_options(entries: &[(&str, DynamicValue)]) -> ModuleOptions {
    ModuleOptions::new(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), value.clone()))
            .collect(),
    )
}

/// What the module of `engine` logs at init with `custom`, and the class a battery at
/// `percentage` percent gets from it.
fn class_with(engine: &str, custom: ModuleOptions, percentage: f64) -> (String, String) {
    let hub = hub_with(percentage, ChargeState::Discharging);
    let mut module = None;
    let logs = cranky_test_utils::capture_logs(|| {
        module = Some(build_module_with((engine, custom), &hub, &top_bar()));
    });
    let tree = render_in_bar(module.unwrap().as_ref(), &top_bar());
    (logs, item_class(&tree))
}

#[test]
fn test_a_threshold_that_is_not_a_number_from_0_to_100_keeps_the_default_and_warns() {
    let rejected = [
        DynamicValue::String("50".to_string()),
        DynamicValue::Bool(true),
        DynamicValue::Map(HashMap::new()),
        DynamicValue::Number(-1.0),
        DynamicValue::Number(101.0),
        DynamicValue::Number(f64::NAN),
        DynamicValue::Number(f64::INFINITY),
    ];
    for engine in ENGINES {
        for value in &rejected {
            // The defaults are low 20 and critical 10: 15 is low, 5 is critical, 25 is normal.
            let low = mixed_options(&[("low", value.clone())]);
            let (logs, class) = class_with(engine, low, 25.0);
            assert!(logs.contains("option low"), "{engine} {value:?}: {logs}");
            assert!(class.contains("normal"), "{engine} {value:?}");
            let critical = mixed_options(&[("critical", value.clone())]);
            let (logs, class) = class_with(engine, critical, 15.0);
            assert!(
                logs.contains("option critical"),
                "{engine} {value:?}: {logs}"
            );
            assert!(class.contains("warning"), "{engine} {value:?}");
        }
    }
}

#[test]
fn test_thresholds_at_the_edges_of_the_range_are_accepted_without_a_warning() {
    for engine in ENGINES {
        let both = options(&[("low", 100.0), ("critical", 0.0)]);
        let (logs, class) = class_with(engine, both, 99.0);
        assert!(!logs.contains("WARN"), "{engine}: {logs}");
        assert!(class.contains("warning"), "{engine}");
        let equal = options(&[("low", 30.0), ("critical", 30.0)]);
        let (logs, class) = class_with(engine, equal, 30.0);
        assert!(!logs.contains("WARN"), "{engine}: {logs}");
        assert!(class.contains("critical"), "{engine}");
    }
}

#[test]
fn test_a_threshold_that_would_put_critical_above_low_is_refused_and_warns() {
    for engine in ENGINES {
        // low 5 against the default critical 10, and critical 30 against the default low 20.
        let (logs, class) = class_with(engine, options(&[("low", 5.0)]), 15.0);
        assert!(logs.contains("option low"), "{engine}: {logs}");
        assert!(class.contains("warning"), "{engine}");
        let (logs, class) = class_with(engine, options(&[("critical", 30.0)]), 25.0);
        assert!(logs.contains("option critical"), "{engine}: {logs}");
        assert!(class.contains("normal"), "{engine}");
        // Both given and crossed: both are refused.
        let crossed = options(&[("low", 40.0), ("critical", 60.0)]);
        let (logs, class) = class_with(engine, crossed, 50.0);
        assert!(
            logs.contains("option low") && logs.contains("option critical"),
            "{engine}"
        );
        assert!(class.contains("normal"), "{engine}");
    }
}

#[test]
fn test_a_valid_threshold_is_kept_beside_a_refused_one() {
    for engine in ENGINES {
        let mixed = mixed_options(&[
            ("low", DynamicValue::Number(50.0)),
            ("critical", DynamicValue::String("5".to_string())),
        ]);
        let (logs, class) = class_with(engine, mixed, 40.0);
        assert!(logs.contains("option critical"), "{engine}: {logs}");
        assert!(!logs.contains("option low"), "{engine}: {logs}");
        assert!(class.contains("warning"), "{engine}");
    }
}

#[test]
fn test_show_percentage_off_leaves_only_the_icon() {
    let off = ModuleOptions::new(HashMap::from([(
        "show_percentage".to_string(),
        DynamicValue::Bool(false),
    )]));
    for engine in ENGINES {
        let hub = hub_with(73.0, ChargeState::Discharging);
        let module = build_module_with((engine, off.clone()), &hub, &top_bar());
        let tree = render_in_bar(module.as_ref(), &top_bar());
        assert_eq!(texts(&tree), ["󰂁"], "{engine}");
    }
}

#[test]
fn test_a_machine_without_a_battery_renders_an_empty_container() {
    let hub = SignalHub::new(Config::default());
    for engine in ENGINES {
        let tree = render(engine, &hub, &top_bar());
        assert!(tree.children().is_empty(), "{engine}");
        assert!(tree.on_click().is_none(), "{engine}");
        let vertical = render(engine, &hub, &vertical_bar(Edge::Left));
        assert_eq!(shape(&tree), shape(&vertical), "{engine}");
    }
    assert_eq!(
        shape(&render("lua", &hub, &top_bar())),
        shape(&render("rhai", &hub, &top_bar()))
    );
}

#[test]
fn test_a_vertical_bar_shows_the_level_under_the_plate_and_in_its_tooltip() {
    for engine in ENGINES {
        let hub = hub_with(73.0, ChargeState::Discharging);
        let bar = vertical_bar(Edge::Right);
        let tree = render(engine, &hub, &bar);
        assert_eq!(texts(&tree), ["󰂁", "73"], "{engine}");
        assert_eq!(
            texts(tree.tooltip().expect("a tooltip")),
            ["battery 73%. fine."],
            "{engine}"
        );
    }
}

/// The tooltip of a vertical bar at `percentage` in `state`, with `remarks`.
fn tooltip_text(engine: &str, (percentage, state): (f64, ChargeState), remarks: Remarks) -> String {
    let hub = hub_with(percentage, state);
    let mut module = init_worded(("battery", engine), remarks);
    let signals = module.subscriptions().to_vec();
    module.refresh(&hub, &signals);
    let tree = render_in_bar(module.as_ref(), &vertical_bar(Edge::Left));
    texts(tree.tooltip().expect("a tooltip")).swap_remove(0)
}

/// A charge, its tooltip with remarks on and its tooltip with them off.
const TOOLTIPS: [((f64, ChargeState), &str, &str); 4] = [
    (
        (87.0, ChargeState::Discharging),
        "battery 87%. fine.",
        "battery 87%.",
    ),
    (
        (18.0, ChargeState::Discharging),
        "battery 18%. you knew.",
        "battery 18%.",
    ),
    (
        (7.0, ChargeState::Discharging),
        "battery 7%. plug it in. now would be good.",
        "battery 7%. plug it in.",
    ),
    (
        (7.0, ChargeState::Charging),
        "battery 7%. fine.",
        "battery 7%.",
    ),
];

#[test]
fn test_the_tooltip_says_what_the_level_asks_and_the_remark_only_while_remarks_are_on() {
    for engine in ENGINES {
        for (charge, with, without) in TOOLTIPS {
            let shown = tooltip_text(engine, charge, Remarks::Shown);
            assert_eq!(shown, with, "{engine}");
            let hidden = tooltip_text(engine, charge, Remarks::Hidden);
            assert_eq!(hidden, without, "{engine}");
        }
    }
}

/// Calls the script function `function` of `module` as a click on `DP-1`.
fn call_on_dp1(module: &mut dyn AnyModulePort, function: &str) {
    let args = ScriptArgs::new(ScriptCtx::click(Some(&MonitorId::new("DP-1"))), &[]);
    module
        .call_function_with_args(&FunctionName::new(function), &args)
        .unwrap();
}

/// The popup of `module` on `DP-1` after calling `function`, if it has one.
fn popup_after(
    module: &mut dyn AnyModulePort,
    function: &str,
    bar: &BarView,
) -> Option<Vec<String>> {
    call_on_dp1(module, function);
    let tree = render_in_bar(module, bar);
    tree.popup().map(|popup| texts(popup.content()))
}

/// The texts of the popup of a battery at 73 % discharging: each row's label and value.
const POPUP_TEXTS: [&str; 8] = [
    "STATE",
    "discharging",
    "LEFT",
    "1h 30m",
    "POWER",
    "7.5 W",
    "HEALTH",
    "88%",
];

#[test]
fn test_a_click_toggles_a_popup_with_time_power_and_health() {
    for engine in ENGINES {
        let hub = hub_with(73.0, ChargeState::Discharging);
        let mut module = build_module(engine, &hub, &top_bar());
        assert!(render_in_bar(module.as_ref(), &top_bar()).popup().is_none());

        let open = popup_after(module.as_mut(), "toggle_popup", &top_bar());
        let expected = POPUP_TEXTS.map(String::from);
        assert_eq!(open.as_deref(), Some(&expected[..]), "{engine}");

        assert_eq!(
            popup_after(module.as_mut(), "on_popup_dismiss", &top_bar()),
            None
        );
        assert!(popup_after(module.as_mut(), "toggle_popup", &top_bar()).is_some());
        assert!(popup_after(module.as_mut(), "toggle_popup", &top_bar()).is_none());
    }
}

#[test]
fn test_a_charging_battery_counts_down_to_full() {
    for engine in ENGINES {
        let hub = hub_with(40.0, ChargeState::Charging);
        let mut module = build_module(engine, &hub, &top_bar());
        let rows = popup_after(module.as_mut(), "toggle_popup", &top_bar()).unwrap();
        assert_eq!(rows.get(3).map(String::as_str), Some("30m"), "{engine}");
    }
}

#[test]
fn test_an_unknown_time_is_said_so() {
    for engine in ENGINES {
        let unknown = BatteryReading::new(50.0, ChargeState::Discharging);
        let hub = SignalHub::new(Config::default());
        hub.battery_tx()
            .send(BatteryState::new(unknown, Vec::new()))
            .unwrap();
        let mut module = build_module(engine, &hub, &top_bar());
        let rows = popup_after(module.as_mut(), "toggle_popup", &top_bar()).unwrap();
        assert_eq!(
            rows.get(3).map(String::as_str),
            Some("unknown. guess."),
            "{engine}"
        );
        assert_eq!(rows.len(), 6, "no health row without a health: {engine}");
    }
}

#[test]
fn test_the_popup_lists_each_battery_when_there_are_several() {
    for engine in ENGINES {
        let mut module = build_module(engine, &hub_with_two_batteries(), &top_bar());
        let rows = popup_after(module.as_mut(), "toggle_popup", &top_bar()).unwrap();
        let tail: Vec<&str> = rows.iter().skip(8).map(String::as_str).collect();
        assert_eq!(
            tail,
            [
                "battery_BAT0",
                "90%, discharging",
                "battery_BAT1",
                "30%, charging"
            ],
            "{engine}"
        );
    }
}

#[test]
fn test_lua_and_rhai_render_the_same_tree_closed_and_open() {
    let hubs = [
        hub_with(73.0, ChargeState::Discharging),
        hub_with(5.0, ChargeState::Charging),
        hub_with_two_batteries(),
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
            call_on_dp1(lua.as_mut(), "toggle_popup");
            call_on_dp1(rhai.as_mut(), "toggle_popup");
            assert_eq!(
                shape(&render_in_bar(lua.as_ref(), &bar)),
                shape(&render_in_bar(rhai.as_ref(), &bar))
            );
        }
    }
}

/// Calls `function` of `module` as a click on `monitor`.
fn click_function(module: &mut dyn AnyModulePort, function: &str, monitor: &str) {
    let args = ScriptArgs::new(ScriptCtx::click(Some(&MonitorId::new(monitor))), &[]);
    module
        .call_function_with_args(&FunctionName::new(function), &args)
        .unwrap();
}

#[test]
fn test_the_popup_opens_and_closes_per_monitor_lua_and_rhai() {
    for engine in ENGINES {
        let hub = hub_with(73.0, ChargeState::Discharging);
        let mut module = build_module(engine, &hub, &top_bar());
        let open_on = |module: &dyn AnyModulePort, monitor: &str| {
            render_on(module, monitor).popup().is_some()
        };

        click_function(module.as_mut(), "toggle_popup", "DP-1");
        assert!(open_on(module.as_ref(), "DP-1"), "{engine}");
        assert!(!open_on(module.as_ref(), "DP-2"), "{engine}");

        click_function(module.as_mut(), "toggle_popup", "DP-2");
        click_function(module.as_mut(), "on_popup_dismiss", "DP-1");
        assert!(!open_on(module.as_ref(), "DP-1"), "{engine}");
        assert!(open_on(module.as_ref(), "DP-2"), "{engine}");

        click_function(module.as_mut(), "toggle_popup", "DP-2");
        assert!(!open_on(module.as_ref(), "DP-2"), "{engine}");
    }
}
