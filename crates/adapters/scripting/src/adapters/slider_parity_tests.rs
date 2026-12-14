//! A slider written in Lua and in Rhai becomes the same node: the two engines read it by
//! different code, and these cases keep their ranges, fallbacks and value from drifting.
use crate::adapters::lua::tests::support::eval_node as lua_node;
use crate::adapters::rhai::tests::support::render_body as rhai_node;
use cranky_render::styling::domain::Orientation;
use cranky_render::vdom::domain::{NodeTag, UiAction, VNode, VNodeKind};
use cranky_test_utils::capture_logs;

/// `node` as text without the identity every node gets when it is made.
fn shape(node: &VNode) -> String {
    let text = format!("{node:?}");
    let mut shape = String::new();
    let mut rest = text.as_str();
    while let Some(start) = rest.find("node_id: NodeId(") {
        let (before, after) = rest.split_at(start);
        shape.push_str(before);
        rest = after.split_once(')').map_or("", |(_, tail)| tail);
    }
    shape.push_str(rest);
    shape
}

/// Asserts the Lua expression `lua` and the Rhai expression `rhai` make the same node, and
/// returns it.
fn same_node(lua: &str, rhai: &str) -> VNode {
    let from_lua = lua_node(&format!("return {lua}"));
    let from_rhai = rhai_node(rhai);
    assert_eq!(shape(&from_lua), shape(&from_rhai), "{lua} vs {rhai}");
    from_lua
}

/// The fraction and the range numbers of the slider `node`.
fn read(node: &VNode) -> (f32, [f32; 3]) {
    let VNodeKind::Progress {
        value,
        slider: Some(spec),
        ..
    } = node.kind()
    else {
        panic!("not a slider: {node:?}");
    };
    let range = spec.range();
    (value.value(), [range.min(), range.max(), range.step()])
}

fn assert_numbers(actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len(), expected.len());
    for (left, right) in actual.iter().zip(expected) {
        assert!((left - right).abs() < 1e-4, "{actual:?} vs {expected:?}");
    }
}

#[test]
fn both_engines_read_a_slider_table_and_map() {
    let node = same_node(
        r#"{ type = "slider", value = 30, min = 10, max = 50, step = 5, class = "vol",
             on_change = ui.action.call("changed") }"#,
        r#"#{ type: "slider", value: 30, min: 10, max: 50, step: 5, class: "vol",
              on_change: ui.action.script_call("changed") }"#,
    );
    let (fraction, numbers) = read(&node);
    assert_numbers(&[fraction], &[0.5]);
    assert_numbers(&numbers, &[10.0, 50.0, 5.0]);
    assert_eq!(node.tag(), NodeTag::Slider);
    let VNodeKind::Progress {
        slider: Some(spec), ..
    } = node.kind()
    else {
        panic!("a slider");
    };
    assert!(matches!(spec.on_change(), Some(UiAction::ScriptCall(_))));
}

#[test]
fn both_engines_read_the_ui_slider_constructor_the_same_way_as_a_table() {
    let by_table = same_node(
        r#"{ type = "slider", value = 70, on_change = ui.action.call("changed") }"#,
        r#"#{ type: "slider", value: 70, on_change: ui.action.script_call("changed") }"#,
    );
    let by_call = same_node(
        r#"ui.slider(70, { on_change = ui.action.call("changed") })"#,
        r#"ui.slider(70, #{ on_change: ui.action.script_call("changed") })"#,
    );
    let by_one_table = same_node(
        r#"ui.slider({ value = 70, on_change = ui.action.call("changed") })"#,
        r#"ui.slider(#{ value: 70, on_change: ui.action.script_call("changed") })"#,
    );
    assert_eq!(shape(&by_table), shape(&by_call));
    assert_eq!(shape(&by_table), shape(&by_one_table));
    assert_numbers(&[read(&by_call).0], &[0.7]);
}

#[test]
fn both_engines_take_a_float_value_and_default_the_range() {
    let node = same_node("ui.slider(12.5)", "ui.slider(12.5)");
    let (fraction, numbers) = read(&node);
    assert_numbers(&[fraction], &[0.13]);
    assert_numbers(&numbers, &[0.0, 100.0, 1.0]);
    let bare = same_node(r#"{ type = "slider" }"#, r#"#{ type: "slider" }"#);
    assert_numbers(&[read(&bare).0], &[0.0]);
}

#[test]
fn both_engines_hold_the_value_inside_the_range_and_on_the_step() {
    let high = same_node(
        r#"{ type = "slider", value = 900, max = 20 }"#,
        r#"#{ type: "slider", value: 900, max: 20 }"#,
    );
    assert_numbers(&[read(&high).0], &[1.0]);
    let low = same_node(
        r#"{ type = "slider", value = -4, min = 5, max = 15 }"#,
        r#"#{ type: "slider", value: -4, min: 5, max: 15 }"#,
    );
    assert_numbers(&[read(&low).0], &[0.0]);
    let snapped = same_node(
        r#"{ type = "slider", value = 47, step = 10 }"#,
        r#"#{ type: "slider", value: 47, step: 10 }"#,
    );
    assert_numbers(&[read(&snapped).0], &[0.5]);
}

/// What the two engines make of `lua` and `rhai`, with what they log making it.
fn render_both(lua: &str, rhai: &str) -> (VNode, String) {
    let mut node = None;
    let logs = capture_logs(|| {
        node = Some(same_node(lua, rhai));
    });
    (node.expect("both engines render a node"), logs)
}

#[test]
fn both_engines_fall_back_on_a_bad_range_with_one_warning_each() {
    let (node, logs) = render_both(
        r#"{ type = "slider", value = 5, min = 10, max = 5, step = 0 }"#,
        r#"#{ type: "slider", value: 5, min: 10, max: 5, step: 0 }"#,
    );
    let (_, numbers) = read(&node);
    assert_numbers(&numbers, &[0.0, 100.0, 1.0]);
    assert_eq!(logs.matches("`min` and `max`").count(), 2, "{logs}");
    assert_eq!(logs.matches("`step` must").count(), 2, "{logs}");
}

#[test]
fn both_engines_treat_a_value_that_is_not_a_number_as_a_bad_one() {
    let (node, logs) = render_both(
        r#"{ type = "slider", value = "loud", min = "low", step = true }"#,
        r#"#{ type: "slider", value: "loud", min: "low", step: true }"#,
    );
    let (fraction, numbers) = read(&node);
    assert_numbers(&[fraction], &[0.0]);
    assert_numbers(&numbers, &[0.0, 100.0, 1.0]);
    assert_eq!(logs.matches("slider `").count(), 4, "{logs}");
}

#[test]
fn both_engines_read_the_orientation_of_a_slider_like_a_progress_bar() {
    let node = same_node(
        r#"{ type = "slider", orientation = "Vertical" }"#,
        r#"#{ type: "slider", orientation: "Vertical" }"#,
    );
    let VNodeKind::Progress { orientation, .. } = node.kind() else {
        panic!("a slider");
    };
    assert_eq!(*orientation, Orientation::Vertical);
}

#[test]
fn both_engines_find_a_slider_below_a_container() {
    let node = same_node(
        r#"ui.flex({ type = "flex", children = { ui.slider(50) } })"#,
        r"ui.flex(#{ children: [ui.slider(50)] })",
    );
    let child = node.children().first().expect("a child");
    assert_numbers(&[read(child).0], &[0.5]);
}

#[test]
fn a_progress_bar_is_not_a_slider() {
    let node = same_node(r"ui.progress(0.5)", r"ui.progress(0.5)");
    assert_eq!(node.tag(), NodeTag::Progress);
    let VNodeKind::Progress { slider, .. } = node.kind() else {
        panic!("a progress bar");
    };
    assert!(slider.is_none());
}
