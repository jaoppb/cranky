//! Tests of the built-in volume module, run against the Lua and the Rhai script so the two stay
//! mirrored.

use super::tests::collect_texts;
use super::vertical_bar_helper_tests::{init_in_bar, init_worded, render_in_bar, vertical_bar};
use cranky_config::domain::{Config, Remarks};
use cranky_events::core::PointerButton;
use cranky_events::signals::SignalHub;
use cranky_events::state::audio::{
    AudioChange, AudioDevice, AudioRequest, AudioState, AudioTarget, Mute,
};
use cranky_module_runtime::ports::{AnyModulePort, BarView, ScriptArgs, ScriptCtx};
use cranky_primitives::{BarName, DynamicValue, Edge, FunctionName, ModuleOptions, MonitorId};
use cranky_render::styling::adapters::fs_loader::CompositeStyleResolver;
use cranky_render::styling::adapters::lightningcss::LightningCssAdapter;
use cranky_render::styling::domain::{
    ClassName, ComputedStyle, ElementIdentity, ElementQuery, InheritedStyle, StyleSheetName,
};
use cranky_render::styling::ports::{CssParserPort, StyleResolverPort};
use cranky_render::vdom::domain::{UiAction, VNode};
use std::collections::HashMap;

const ENGINES: [&str; 2] = ["lua", "rhai"];

fn top_bar() -> BarView {
    BarView::new(BarName::new("top").unwrap(), Edge::Top, 30)
}

fn device(description: &str, volume: u32, muted: Mute) -> AudioDevice {
    AudioDevice::new(("alsa".to_string(), description.to_string()), volume, muted)
}

/// A hub whose audio is `state`.
fn hub_of(state: AudioState) -> SignalHub {
    let hub = SignalHub::new(Config::default());
    hub.audio_tx().send(state).unwrap();
    hub
}

/// A hub whose output is at `volume`, with an input at 80 % beside it.
fn hub_with(volume: u32, muted: Mute) -> SignalHub {
    hub_of(AudioState::connected(
        Some(device("Speakers", volume, muted)),
        Some(device("Microphone", 80, Mute::Unmuted)),
    ))
}

fn options(entries: &[(&str, DynamicValue)]) -> ModuleOptions {
    ModuleOptions::new(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), value.clone()))
            .collect::<HashMap<_, _>>(),
    )
}

fn source_options() -> ModuleOptions {
    options(&[("device", DynamicValue::String("source".to_string()))])
}

/// The module of `engine` in `bar` with `options`, refreshed from `hub`.
fn build_module_with(
    (engine, options): (&str, ModuleOptions),
    hub: &SignalHub,
    bar: &BarView,
) -> Box<dyn AnyModulePort> {
    let mut module = init_in_bar(("volume", engine), options, bar);
    let signals = module.subscriptions().to_vec();
    module.refresh(hub, &signals);
    module
}

fn build_module(engine: &str, hub: &SignalHub) -> Box<dyn AnyModulePort> {
    build_module_with((engine, ModuleOptions::default()), hub, &top_bar())
}

fn render(engine: &str, hub: &SignalHub) -> VNode {
    render_in_bar(build_module(engine, hub).as_ref(), &top_bar())
}

fn texts(tree: &VNode) -> Vec<String> {
    let mut texts = Vec::new();
    collect_texts(tree, &mut texts);
    texts
}

/// The class names of each child of `tree`, as `Debug` writes them.
fn child_classes(tree: &VNode) -> Vec<String> {
    tree.children()
        .iter()
        .map(|child| format!("{:?}", child.class_names()))
        .collect()
}

/// The function a `button` click on `tree` calls, when it calls one.
fn click_call(tree: &VNode, button: PointerButton) -> Option<String> {
    match tree.on_click()?.get(button)? {
        UiAction::ScriptCall(call) => Some(call.function().as_str().to_string()),
        _ => None,
    }
}

fn click() -> ScriptArgs {
    ScriptArgs::new(ScriptCtx::click(Some(&MonitorId::new("DP-1"))), &[])
}

fn call(module: &mut dyn AnyModulePort, function: &str) {
    module
        .call_function_with_args(&FunctionName::new(function), &click())
        .unwrap();
}

fn scroll(module: &mut dyn AnyModulePort, monitor: &str, (axis, amount): (&str, f64)) {
    let args = ScriptArgs::new(
        ScriptCtx::scroll(&MonitorId::new(monitor), axis, amount),
        &[],
    );
    module
        .call_function_with_args(&FunctionName::new("scrolled"), &args)
        .unwrap();
}

fn queued(module: &mut dyn AnyModulePort) -> Vec<AudioRequest> {
    module.take_audio_requests()
}

const fn sink(change: AudioChange) -> AudioRequest {
    AudioRequest::new(AudioTarget::Sink, change)
}

const fn step(delta: i64) -> AudioRequest {
    sink(AudioChange::StepVolume(delta))
}

#[test]
fn test_the_icon_follows_the_third_of_the_level_and_the_text_is_the_reported_percent() {
    for engine in ENGINES {
        for (volume, icon) in [
            (0, "󰕿"),
            (33, "󰕿"),
            (34, "󰖀"),
            (50, "󰖀"),
            (66, "󰖀"),
            (67, "󰕾"),
            (100, "󰕾"),
            (130, "󰕾"),
        ] {
            let tree = render(engine, &hub_with(volume, Mute::Unmuted));
            assert_eq!(
                texts(&tree),
                [icon, &volume.to_string()],
                "{engine} {volume}"
            );
        }
    }
}

#[test]
fn test_muted_reads_off_and_dims_the_plate_and_the_value() {
    for engine in ENGINES {
        for volume in [50, 120] {
            let tree = render(engine, &hub_with(volume, Mute::Muted));
            assert_eq!(texts(&tree), ["󰖁", "off"], "{engine} {volume}");
            let classes = child_classes(&tree);
            assert!(
                classes.iter().all(|class| class.contains("muted")),
                "{engine}: {classes:?}"
            );
            assert!(!classes.concat().contains("warning"), "{engine}");
        }
        let audible = render(engine, &hub_with(50, Mute::Unmuted));
        let classes = child_classes(&audible).concat();
        assert!(!classes.contains("muted"), "{engine}: {classes}");
    }
}

#[test]
fn test_the_plate_warns_only_over_100_percent() {
    for engine in ENGINES {
        for (volume, warns) in [(100, false), (101, true)] {
            let tree = render(engine, &hub_with(volume, Mute::Unmuted));
            let classes = child_classes(&tree);
            let plate = classes.first().expect("a plate");
            assert_eq!(plate.contains("warning"), warns, "{engine} {volume}");
        }
    }
}

/// The style `volume.css`, or `css`, gives a `text` of `classes`, over the built-in palette.
fn style_of(css: &str, classes: &[&str]) -> ComputedStyle {
    let base = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/styles/base.css"
    ));
    let parser = LightningCssAdapter::new();
    let sheets = [("base", base), ("volume", css)].map(|(name, css)| {
        parser
            .parse_stylesheet(StyleSheetName::new(name).unwrap(), css)
            .unwrap()
    });
    let classes: Vec<ClassName> = classes
        .iter()
        .map(|class| ClassName::new(*class).unwrap())
        .collect();
    let query = ElementQuery::new(ElementIdentity::new("text", None, &classes), &[], None);
    CompositeStyleResolver::new(sheets.into())
        .resolve_style(&query, &InheritedStyle::default())
        .0
}

#[test]
fn test_the_sheet_dims_a_muted_value_with_the_muted_colour() {
    let sheet = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/styles/volume.css"
    ));
    // Forcing the muted colour changes nothing about a muted value: the sheet already resolves
    // to it.
    let forced = format!("{sheet} .value.muted {{ color: var(--muted); }}");
    let shown = |css: &str, classes: &[&str]| format!("{:?}", style_of(css, classes));
    let dimmed = shown(sheet, &["value", "muted"]);
    assert_eq!(dimmed, shown(&forced, &["value", "muted"]));
    assert_ne!(dimmed, shown(sheet, &["value"]));
}

/// What the value reads at `volume`.
fn volume_shown(volume: u32, muted: Mute) -> String {
    if matches!(muted, Mute::Muted) {
        "off".to_string()
    } else {
        volume.to_string()
    }
}

#[test]
fn test_a_source_shows_the_input_with_a_microphone_at_any_level() {
    for engine in ENGINES {
        for (volume, muted, icon) in [
            (0, Mute::Unmuted, "󰍬"),
            (100, Mute::Unmuted, "󰍬"),
            (50, Mute::Muted, "󰍭"),
        ] {
            let hub = hub_of(AudioState::connected(
                None,
                Some(device("Microphone", volume, muted)),
            ));
            let module = build_module_with((engine, source_options()), &hub, &top_bar());
            let tree = render_in_bar(module.as_ref(), &top_bar());
            assert_eq!(
                texts(&tree),
                [icon, &volume_shown(volume, muted)],
                "{engine} {volume}"
            );
        }
    }
}

#[test]
fn test_no_server_or_no_device_of_the_kind_renders_an_empty_container() {
    let only_input = AudioState::connected(None, Some(device("Microphone", 80, Mute::Unmuted)));
    for hub in [
        SignalHub::new(Config::default()),
        hub_of(AudioState::default()),
        hub_of(only_input),
    ] {
        for engine in ENGINES {
            let tree = render(engine, &hub);
            assert!(tree.children().is_empty(), "{engine}");
            assert!(tree.on_click().is_none(), "{engine}");
            assert!(tree.on_scroll().is_none(), "{engine}");
            assert!(tree.tooltip().is_none(), "{engine}");
        }
    }
}

#[test]
fn test_a_vertical_bar_shows_the_number_under_the_plate_as_a_horizontal_one_does() {
    let bar = vertical_bar(Edge::Right);
    for engine in ENGINES {
        let module = build_module_with(
            (engine, ModuleOptions::default()),
            &hub_with(70, Mute::Unmuted),
            &bar,
        );
        let tree = render_in_bar(module.as_ref(), &bar);
        assert_eq!(texts(&tree), ["󰕾", "70"], "{engine}");
    }
}

#[test]
fn test_both_orientations_have_a_tooltip_of_the_description_and_percent() {
    for engine in ENGINES {
        for bar in [top_bar(), vertical_bar(Edge::Left)] {
            let module = build_module_with(
                (engine, ModuleOptions::default()),
                &hub_with(70, Mute::Unmuted),
                &bar,
            );
            let tree = render_in_bar(module.as_ref(), &bar);
            let tooltip = tree.tooltip().expect("a tooltip");
            assert_eq!(
                texts(tooltip),
                ["Speakers", "70%. loud enough."],
                "{engine}"
            );
        }
    }
}

/// The second line of the tooltip of an output at `level`, with `remarks`.
fn tooltip_line(engine: &str, (volume, muted): (u32, Mute), remarks: Remarks) -> String {
    let hub = hub_with(volume, muted);
    let mut module = init_worded(("volume", engine), remarks);
    let signals = module.subscriptions().to_vec();
    module.refresh(&hub, &signals);
    let tree = render_in_bar(module.as_ref(), &top_bar());
    texts(tree.tooltip().expect("a tooltip")).swap_remove(1)
}

#[test]
fn test_the_tooltip_says_the_fact_and_the_remark_only_while_remarks_are_on() {
    for engine in ENGINES {
        for (level, with, without) in [
            ((45, Mute::Unmuted), "45%. loud enough.", "45%."),
            ((45, Mute::Muted), "muted. finally.", "muted."),
            ((120, Mute::Unmuted), "120%. your ears, not mine.", "120%."),
            ((120, Mute::Muted), "muted. finally.", "muted."),
        ] {
            assert_eq!(
                tooltip_line(engine, level, Remarks::Shown),
                with,
                "{engine}"
            );
            assert_eq!(
                tooltip_line(engine, level, Remarks::Hidden),
                without,
                "{engine}"
            );
        }
    }
}

#[test]
fn test_show_percentage_off_leaves_the_plate_alone() {
    let off = options(&[("show_percentage", DynamicValue::Bool(false))]);
    for engine in ENGINES {
        let module = build_module_with(
            (engine, off.clone()),
            &hub_with(70, Mute::Unmuted),
            &top_bar(),
        );
        let tree = render_in_bar(module.as_ref(), &top_bar());
        assert_eq!(texts(&tree), ["󰕾"], "{engine}");
    }
}

#[test]
fn test_a_left_click_toggles_mute_and_middle_and_right_do_nothing() {
    for engine in ENGINES {
        let hub = hub_with(70, Mute::Unmuted);
        let mut module = build_module(engine, &hub);
        let tree = render_in_bar(module.as_ref(), &top_bar());
        assert_eq!(
            click_call(&tree, PointerButton::Left).as_deref(),
            Some("toggle_device_mute"),
            "{engine}"
        );
        assert_eq!(click_call(&tree, PointerButton::Middle), None, "{engine}");
        assert_eq!(click_call(&tree, PointerButton::Right), None, "{engine}");
        call(module.as_mut(), "toggle_device_mute");
        assert_eq!(
            queued(module.as_mut()),
            [sink(AudioChange::ToggleMute)],
            "{engine}"
        );
    }
}

#[test]
fn test_the_item_has_no_step_areas_and_keeps_the_step_functions() {
    for engine in ENGINES {
        let mut module = build_module(engine, &hub_with(70, Mute::Unmuted));
        let tree = render_in_bar(module.as_ref(), &top_bar());
        for child in tree.children() {
            assert!(child.on_click().is_none(), "{engine}");
        }
        call(module.as_mut(), "step_down");
        call(module.as_mut(), "step_up");
        assert_eq!(queued(module.as_mut()), [step(-5), step(5)], "{engine}");
    }
}

#[test]
fn test_a_source_module_changes_the_input() {
    for engine in ENGINES {
        let mut module = build_module_with(
            (engine, source_options()),
            &hub_with(70, Mute::Unmuted),
            &top_bar(),
        );
        call(module.as_mut(), "toggle_device_mute");
        call(module.as_mut(), "step_up");
        scroll(module.as_mut(), "DP-1", ("vertical", 15.0));
        let source = |change| AudioRequest::new(AudioTarget::Source, change);
        assert_eq!(
            queued(module.as_mut()),
            [
                source(AudioChange::ToggleMute),
                source(AudioChange::StepVolume(5)),
                source(AudioChange::StepVolume(-5)),
            ],
            "{engine}"
        );
    }
}

#[test]
fn test_a_notch_of_scroll_sends_one_step_and_smaller_scrolls_add_up() {
    for engine in ENGINES {
        let mut module = build_module(engine, &hub_with(70, Mute::Unmuted));
        scroll(module.as_mut(), "DP-1", ("vertical", -15.0));
        assert_eq!(queued(module.as_mut()), [step(5)], "{engine}");
        scroll(module.as_mut(), "DP-1", ("vertical", 6.0));
        scroll(module.as_mut(), "DP-1", ("vertical", 6.0));
        assert!(queued(module.as_mut()).is_empty(), "{engine}");
        scroll(module.as_mut(), "DP-1", ("vertical", 6.0));
        assert_eq!(queued(module.as_mut()), [step(-5)], "{engine}");
        scroll(module.as_mut(), "DP-1", ("vertical", -45.0));
        assert_eq!(queued(module.as_mut()), [step(5); 3], "{engine}");
    }
}

#[test]
fn test_scroll_drops_the_rest_on_turning_back_and_reads_both_axes_per_monitor() {
    for engine in ENGINES {
        let mut module = build_module(engine, &hub_with(70, Mute::Unmuted));
        scroll(module.as_mut(), "DP-1", ("vertical", -10.0));
        scroll(module.as_mut(), "DP-1", ("vertical", 10.0));
        scroll(module.as_mut(), "DP-2", ("vertical", 10.0));
        assert!(queued(module.as_mut()).is_empty(), "{engine}");
        scroll(module.as_mut(), "DP-1", ("vertical", 5.0));
        assert_eq!(queued(module.as_mut()), [step(-5)], "{engine}");
        scroll(module.as_mut(), "DP-1", ("horizontal", 15.0));
        scroll(module.as_mut(), "DP-1", ("diagonal", 30.0));
        assert_eq!(queued(module.as_mut()), [step(5)], "{engine}");
    }
}

#[test]
fn test_the_item_calls_scrolled_on_scroll() {
    for engine in ENGINES {
        let tree = render(engine, &hub_with(70, Mute::Unmuted));
        let Some(UiAction::ScriptCall(call)) = tree.on_scroll() else {
            panic!("{engine}: no scroll call");
        };
        assert_eq!(call.function().as_str(), "scrolled", "{engine}");
    }
}

/// What the module of `engine` logs at init with `custom`, what it then shows and what a
/// `step_down` asks for.
fn run_with(engine: &str, custom: ModuleOptions) -> (String, Vec<String>, Vec<AudioRequest>) {
    let hub = hub_with(70, Mute::Unmuted);
    let mut module = None;
    let logs = cranky_test_utils::capture_logs(|| {
        module = Some(build_module_with((engine, custom), &hub, &top_bar()));
    });
    let mut module = module.unwrap();
    let shown = texts(&render_in_bar(module.as_ref(), &top_bar()));
    call(module.as_mut(), "step_down");
    (logs, shown, queued(module.as_mut()))
}

/// Option values the module must refuse, each under the key it is given as.
fn rejected_options() -> Vec<(&'static str, DynamicValue)> {
    let number = DynamicValue::Number;
    let text = |value: &str| DynamicValue::String(value.to_string());
    vec![
        ("step", text("10")),
        ("step", DynamicValue::Bool(true)),
        ("step", number(0.0)),
        ("step", number(0.4)),
        ("step", number(-5.0)),
        ("step", number(100.5)),
        ("step", number(f64::NAN)),
        ("step", number(f64::INFINITY)),
        ("device", text("speakers")),
        ("device", number(1.0)),
        ("device", DynamicValue::Bool(true)),
        ("show_percentage", text("no")),
        ("show_percentage", number(0.0)),
    ]
}

#[test]
fn test_a_bad_option_warns_and_keeps_the_default() {
    for engine in ENGINES {
        for (key, value) in rejected_options() {
            let (logs, shown, requests) = run_with(engine, options(&[(key, value.clone())]));
            let context = format!("{engine} {key} = {value:?}: {logs}");
            assert!(logs.contains(&format!("volume: option {key}")), "{context}");
            assert_eq!(shown, ["󰕾", "70"], "{context}");
            assert_eq!(requests, [step(-5)], "{context}");
        }
    }
}

#[test]
fn test_a_step_at_the_edges_of_the_range_applies_without_a_warning() {
    for engine in ENGINES {
        for value in [1_i32, 100] {
            let custom = options(&[("step", DynamicValue::Number(f64::from(value)))]);
            let (logs, _, requests) = run_with(engine, custom);
            assert!(!logs.contains("WARN"), "{engine} {value}: {logs}");
            assert_eq!(requests, [step(-i64::from(value))], "{engine} {value}");
        }
    }
}
