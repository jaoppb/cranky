//! Tests of the built-in clock module and its calendar popup, each one run against both the Lua
//! and the Rhai script so the two stay mirrored.

use super::tests::{get_test_env, init_builtin, refresh_time, render_on};
use super::*;
use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use cranky_module_runtime::ports::{ScriptArgs, ScriptCtx};
use cranky_primitives::{FunctionName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::{NodeTag, VNodeKind};
use cranky_test_utils::TestHome;

/// A `format` option and the text the clock shows at 2026-07-28T14:30:45Z (a Tuesday).
const FORMAT_CASES: [(&str, &str); 7] = [
    ("%H:%M", "14:30"),
    ("%a %d %b %H:%M", "Tue 28 Jul 14:30"),
    ("%A %B %e", "Tuesday July 28"),
    ("%e|%k|%l", "28|14| 2"),
    ("100%% %I:%M %p", "100% 02:30 PM"),
    ("%F %T %Z", "2026-07-28 14:30:45 UTC"),
    ("%-d.%-m.%y %j", "28.7.26 209"),
];

/// The text of the clock of `engine`, configured with the `format` option `format`.
fn clock_text(engine: &str, format: &str, refresh: impl Fn(&mut dyn AnyModulePort)) -> String {
    let env = get_test_env();
    let mut clock_mod = init_builtin(&env, ("clock", engine), option("format", format));
    refresh(clock_mod.as_mut());
    let node = render_on(clock_mod.as_ref(), "DP-1");
    let VNodeKind::Text { text } = node.children()[0].kind() else {
        panic!("Expected a text first in the {engine} clock");
    };
    text.as_str().to_string()
}

/// Refreshes `module` with the time of 2026-07-28T14:30:45Z.
fn at_2026_07_28(module: &mut dyn AnyModulePort) {
    refresh_time(module, 1_785_249_045);
}

#[test]
fn test_the_clock_formats_the_time_as_strftime_in_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        for (format, expected) in FORMAT_CASES {
            let text = clock_text(engine, format, at_2026_07_28);
            assert_eq!(text, expected, "{engine} with format {format:?}");
        }
    }
}

#[test]
fn test_the_clock_shows_the_system_time_before_any_time_signal_in_lua_and_rhai() {
    let hub = SignalHub::new(Config::default());
    for engine in ["lua", "rhai"] {
        let text = clock_text(engine, "%Y-%m-%d", |module| module.refresh(&hub, &[]));
        let year = text
            .split('-')
            .next()
            .and_then(|year| year.parse::<i64>().ok());
        assert!(year.is_some_and(|year| year >= 2026), "{engine}: {text:?}");
        assert_eq!(text.len(), 10, "{engine}: {text:?}");
    }
}

/// The built-in clock for `engine_name`, initialised and refreshed to 2026-09-01T12:00:00Z.
fn noon_clock(env: &TestHome, engine_name: &str) -> Box<dyn AnyModulePort> {
    let mut clock_mod = init_builtin(env, ("clock", engine_name), ModuleOptions::default());
    // 2026-09-01T12:00:00Z
    refresh_time(clock_mod.as_mut(), 1_788_264_000);
    clock_mod
}

#[test]
fn test_clock_popup_toggle_lua_and_rhai() {
    let env = get_test_env();

    for engine_name in ["lua", "rhai"] {
        let mut clock_mod = noon_clock(&env, engine_name);

        // Initial state: popup is None
        let node_before = render_on(clock_mod.as_ref(), "DP-1");
        assert!(
            node_before.popup().is_none(),
            "Popup should initially be None for {engine_name}"
        );

        assert_toggle_opens_the_calendar(clock_mod.as_mut(), engine_name);
        assert_dismiss_reopen_and_close(clock_mod.as_mut(), engine_name);
    }
}

/// Checks that toggling the popup of `clock_mod` opens one embedding the calendar module.
fn assert_toggle_opens_the_calendar(clock_mod: &mut dyn AnyModulePort, engine_name: &str) {
    // Toggle popup on
    call_on_dp1(clock_mod, "toggle_popup");
    let node_after_toggle_on = render_on(clock_mod, "DP-1");
    assert!(
        node_after_toggle_on.popup().is_some(),
        "Popup should be Some after toggle_popup on {engine_name}"
    );
    let popup = node_after_toggle_on.popup().unwrap();
    assert_eq!(
        popup.content().tag(),
        NodeTag::Module,
        "Popup content should be a Module node for {engine_name}"
    );
    let VNodeKind::Module { name, .. } = popup.content().kind() else {
        panic!("Popup content should be a Module node for {engine_name}");
    };
    assert_eq!(
        name.as_str(),
        "calendar",
        "Popup should embed the calendar module for {engine_name}"
    );
}

/// The calls that close, reopen and close again an open clock popup: the function,
/// whether the popup is open afterwards, and that state in words.
const DISMISS_REOPEN_CLOSE: [(&str, bool, &str); 3] = [
    // Dismiss popup via on_popup_dismiss
    ("on_popup_dismiss", false, "None after on_popup_dismiss"),
    // Re-open popup
    ("toggle_popup", true, "Some after re-opening"),
    // Toggle popup off
    ("toggle_popup", false, "None after toggle_popup off"),
];

/// Checks that the open popup of `clock_mod` closes on dismiss, reopens on toggle and
/// closes on a second toggle.
fn assert_dismiss_reopen_and_close(clock_mod: &mut dyn AnyModulePort, engine_name: &str) {
    for (function, open, state) in DISMISS_REOPEN_CLOSE {
        call_on_dp1(clock_mod, function);
        assert_eq!(
            render_on(clock_mod, "DP-1").popup().is_some(),
            open,
            "Popup should be {state} on {engine_name}"
        );
    }
}

/// Calls the script function `name` of `module` for DP-1.
fn call_on_dp1(module: &mut dyn AnyModulePort, name: &str) {
    module
        .call_function_with_args(
            &FunctionName::new(name),
            &ScriptArgs::new(ScriptCtx::click(Some(&MonitorId::new("DP-1"))), &[]),
        )
        .unwrap_or_else(|error| panic!("Failed to call {name} for DP-1: {error}"));
}

#[test]
fn test_clock_popup_multi_monitor_isolation() {
    let env = get_test_env();

    for engine_name in ["lua", "rhai"] {
        let mut clock_mod = noon_clock(&env, engine_name);

        // Multi-monitor per-monitor popup test
        call_on_dp1(clock_mod.as_mut(), "toggle_popup");
        let node_dp1 = render_on(clock_mod.as_ref(), "DP-1");
        let node_dp2 = render_on(clock_mod.as_ref(), "DP-2");
        assert!(
            node_dp1.popup().is_some(),
            "DP-1 should have popup on {engine_name}"
        );
        assert!(
            node_dp2.popup().is_none(),
            "DP-2 should NOT have popup on {engine_name}"
        );

        // Dismiss DP-1
        call_on_dp1(clock_mod.as_mut(), "on_popup_dismiss");
        let node_dp1_dismissed = render_on(clock_mod.as_ref(), "DP-1");
        assert!(
            node_dp1_dismissed.popup().is_none(),
            "DP-1 popup should be None after dismiss on {engine_name}"
        );
    }
}

/// The lines of text a clock of `engine` renders at 2026-07-28T14:30:45Z as a module of `bar`,
/// configured with `options`, and the tag of its root.
fn clock_lines(
    engine: &str,
    options: ModuleOptions,
    bar: &cranky_module_runtime::ports::BarView,
) -> (NodeTag, Vec<String>) {
    use super::vertical_bar_helper_tests::{init_in_bar, render_in_bar};
    let mut clock_mod = init_in_bar(("clock", engine), options, bar);
    refresh_time(clock_mod.as_mut(), 1_785_249_045);
    let node = render_in_bar(clock_mod.as_ref(), bar);
    let text_of = |node: &cranky_render::vdom::domain::VNode| match node.kind() {
        VNodeKind::Text { text } => Some(text.as_str().to_string()),
        _ => None,
    };
    let lines = node.children().iter().filter_map(text_of).collect();
    (node.tag(), lines)
}

fn option(key: &str, value: &str) -> ModuleOptions {
    options(&[(key, value)])
}

fn options(pairs: &[(&str, &str)]) -> ModuleOptions {
    ModuleOptions::new(
        pairs
            .iter()
            .map(|(key, value)| {
                let value = cranky_primitives::DynamicValue::String((*value).to_string());
                ((*key).to_string(), value)
            })
            .collect(),
    )
}

/// Options and the texts a horizontal clock configured with them shows at 2026-07-28T14:30:45Z.
type DateCase = (
    &'static [(&'static str, &'static str)],
    &'static [&'static str],
);

const DATE_CASES: [DateCase; 5] = [
    (&[], &["14:30", "TUE 28 JUL"]),
    (&[("date_format", "")], &["14:30"]),
    (
        &[("date_format", "%A, %e %B")],
        &["14:30", "TUESDAY, 28 JULY"],
    ),
    (&[("date_format", "día %d")], &["14:30", "DíA 28"]),
    (
        &[("format", "%H:%M:%S %d/%m/%Y")],
        &["14:30:45 28/07/2026", "TUE 28 JUL"],
    ),
];

#[test]
fn test_the_date_follows_the_time_in_capitals_unless_date_format_is_empty() {
    use cranky_module_runtime::ports::BarView;
    use cranky_primitives::{BarName, Edge};
    let top = BarView::new(BarName::new("top").unwrap(), Edge::Top, 30);
    for engine in ["lua", "rhai"] {
        for (pairs, expected) in DATE_CASES {
            let (_, lines) = clock_lines(engine, options(pairs), &top);
            assert_eq!(lines, expected, "{engine} {pairs:?}");
        }
    }
}

#[test]
fn test_a_vertical_bar_stacks_the_vertical_format_one_line_per_row() {
    use super::vertical_bar_helper_tests::vertical_bar;
    use cranky_primitives::Edge;
    for engine in ["lua", "rhai"] {
        for edge in [Edge::Left, Edge::Right] {
            let bar = vertical_bar(edge);
            let (tag, lines) = clock_lines(engine, ModuleOptions::default(), &bar);
            assert_eq!(tag, NodeTag::Flex, "{engine} {edge:?}");
            assert_eq!(lines, ["14", "30", "TUE", "28"], "{engine} {edge:?}");
            let custom = options(&[
                ("vertical_format", "%H\n%M\n%S"),
                ("vertical_date_format", ""),
            ]);
            let (_, lines) = clock_lines(engine, custom, &bar);
            assert_eq!(lines, ["14", "30", "45"], "{engine} {edge:?}");
        }
    }
}

#[test]
fn test_a_vertical_bar_ignores_format_and_a_horizontal_one_ignores_vertical_format() {
    use super::vertical_bar_helper_tests::vertical_bar;
    use cranky_module_runtime::ports::BarView;
    use cranky_primitives::{BarName, Edge};
    for engine in ["lua", "rhai"] {
        let (_, lines) = clock_lines(engine, option("format", "%H:%M"), &vertical_bar(Edge::Left));
        assert_eq!(lines, ["14", "30", "TUE", "28"], "{engine}");
        let top = BarView::new(BarName::new("top").unwrap(), Edge::Top, 30);
        let options = option("vertical_format", "%S");
        let (tag, lines) = clock_lines(engine, options, &top);
        assert_eq!(tag, NodeTag::Flex, "{engine}");
        assert_eq!(lines, ["14:30", "TUE 28 JUL"], "{engine}");
    }
}

#[test]
fn test_the_lua_and_the_rhai_clock_render_the_same_tree_in_a_vertical_bar() {
    use super::vertical_bar_helper_tests::{init_in_bar, render_in_bar, vertical_bar};
    use cranky_primitives::Edge;
    let bar = vertical_bar(Edge::Left);
    let shapes: Vec<String> = ["lua", "rhai"]
        .map(|engine| {
            let mut module = init_in_bar(("clock", engine), ModuleOptions::default(), &bar);
            refresh_time(module.as_mut(), 1_785_249_045);
            let node = render_in_bar(module.as_ref(), &bar);
            let kids: Vec<_> = node
                .children()
                .iter()
                .map(|kid| (kid.tag(), kid.class_names().cloned()))
                .collect();
            format!("{:?}.{:?}.{kids:?}", node.tag(), node.class_names())
        })
        .to_vec();
    assert_eq!(shapes[0], shapes[1]);
}

/// What a left click on the clock of `engine` does, with the module options `options`.
fn clock_left_click(engine: &str, options: ModuleOptions) -> cranky_render::vdom::domain::UiAction {
    use cranky_events::core::PointerButton;
    let env = get_test_env();
    let mut clock_mod = init_builtin(&env, ("clock", engine), options);
    refresh_time(clock_mod.as_mut(), 1_785_249_045);
    let node = render_on(clock_mod.as_ref(), "DP-1");
    let handlers = node.on_click().expect("a click handler on the clock");
    handlers
        .get(PointerButton::Left)
        .cloned()
        .expect("an action on the left click")
}

#[test]
fn test_the_clock_on_click_option_runs_that_command_instead_of_the_popup_lua_and_rhai() {
    use cranky_render::vdom::domain::UiAction;
    for engine in ["lua", "rhai"] {
        let custom = clock_left_click(engine, option("on_click", "notify-send hi"));
        assert_eq!(
            custom,
            UiAction::Exec("notify-send hi".to_string()),
            "{engine}"
        );
        let default = clock_left_click(engine, ModuleOptions::default());
        let UiAction::ScriptCall(call) = default else {
            panic!("{engine}: a script call by default, got {default:?}");
        };
        assert!(
            format!("{call:?}").contains("toggle_popup"),
            "{engine}: {call:?}"
        );
    }
}
