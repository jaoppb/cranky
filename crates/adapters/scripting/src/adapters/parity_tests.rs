//! The same element shapes, written as a Lua table and as a Rhai map, become the same node: the
//! two engines read a script's output by different code, and these cases keep them from drifting.
use crate::adapters::lua::convert::LuaMonitor;
use crate::adapters::lua::tests::support::{
    api_state, eval_node as lua_node, eval_node_error as lua_error,
};
use crate::adapters::rhai::tests::support::{render_body as rhai_node, text_of as rhai_text};
use crate::adapters::shared::render::empty_text;
use cranky_module_runtime::ports::empty_flex;
use cranky_primitives::{MonitorFocus, MonitorId, ScriptMonitorInfo};
use cranky_render::vdom::domain::VNode;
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

/// Asserts the Lua table `lua` and the Rhai map `rhai` make the same node.
fn assert_same(lua: &str, rhai: &str) {
    let from_lua = lua_node(&format!("return {lua}"));
    let from_rhai = rhai_node(rhai);
    assert_eq!(shape(&from_lua), shape(&from_rhai), "{lua} vs {rhai}");
}

#[test]
fn test_both_engines_read_text_with_its_selectors() {
    assert_same(
        r#"{ type = "text", text = "hi", class = "a b", id = "x", key = "k" }"#,
        r#"#{ type: "text", text: "hi", class: "a b", id: "x", key: "k" }"#,
    );
}

/// What the two engines make of `lua_bad` and `rhai_bad`, and what they log doing it.
fn render_both(lua_bad: &str, rhai_bad: &str) -> (VNode, VNode, String) {
    let mut nodes = None;
    let logs = capture_logs(|| {
        nodes = Some((lua_node(&format!("return {lua_bad}")), rhai_node(rhai_bad)));
    });
    let Some((from_lua, from_rhai)) = nodes else {
        panic!("both engines render a node");
    };
    (from_lua, from_rhai, logs)
}

/// Asserts the invalid class string in `lua` and in `rhai` is dropped with a warning naming it,
/// and that the node is the one the same script makes without a class.
fn assert_invalid_class_dropped(lua: (&str, &str), rhai: (&str, &str)) {
    let (from_lua, from_rhai, logs) = render_both(lua.0, rhai.0);
    assert_eq!(logs.matches("\"a b$\"").count(), 2, "{logs}");
    assert!(logs.contains("WARN"), "{logs}");
    assert!(from_lua.class_names().is_none(), "{}", lua.0);
    assert_eq!(
        shape(&from_lua),
        shape(&from_rhai),
        "{} vs {}",
        lua.0,
        rhai.0
    );
    assert_eq!(
        shape(&from_lua),
        shape(&lua_node(&format!("return {}", lua.1)))
    );
    assert_eq!(shape(&from_rhai), shape(&rhai_node(rhai.1)));
}

#[test]
fn test_both_engines_drop_an_invalid_class_key_with_a_warning() {
    assert_invalid_class_dropped(
        (
            r#"{ type = "rect", class = "a b$" }"#,
            r#"{ type = "rect" }"#,
        ),
        (
            r#"#{ type: "rect", class: "a b$" }"#,
            r#"#{ type: "rect" }"#,
        ),
    );
}

#[test]
fn test_both_engines_drop_an_invalid_class_argument_with_a_warning() {
    let rect = (r#"ui.rect("a b$")"#, "ui.rect()");
    assert_invalid_class_dropped(rect, rect);
    let text = (r#"ui.text("hi", "a b$")"#, r#"ui.text("hi")"#);
    assert_invalid_class_dropped(text, text);
    let progress = (
        r#"ui.progress(0.5, "horizontal", "a b$")"#,
        "ui.progress(0.5)",
    );
    assert_invalid_class_dropped(progress, progress);
}

#[test]
fn test_both_engines_drop_an_invalid_class_of_a_nested_child() {
    assert_invalid_class_dropped(
        (
            r#"{ type = "flex", children = { { type = "rect", class = "a b$" } } }"#,
            r#"{ type = "flex", children = { { type = "rect" } } }"#,
        ),
        (
            r#"#{ type: "flex", children: [#{ type: "rect", class: "a b$" }] }"#,
            r#"#{ type: "flex", children: [#{ type: "rect" }] }"#,
        ),
    );
}

#[test]
fn test_both_engines_show_a_number_as_text_in_every_form() {
    assert_same(
        r#"{ type = "text", text = 5 }"#,
        r#"#{ type: "text", text: 5 }"#,
    );
    assert_same(
        r#"{ type = "text", text = 1.5 }"#,
        r#"#{ type: "text", text: 1.5 }"#,
    );
    assert_same(
        r#"{ type = "text", text = "5" }"#,
        r#"#{ type: "text", text: 5 }"#,
    );
    assert_same(r"ui.text(5)", r"ui.text(5)");
    assert_same(r#"ui.text(1.5, "a")"#, r#"ui.text(1.5, "a")"#);
    assert_same(r"ui.text({ text = 5 })", r"ui.text(#{ text: 5 })");
    assert_same(r#"{ type = "text", text = 5 }"#, r"ui.text(5)");
}

#[test]
fn test_both_engines_refuse_an_element_without_a_known_type() {
    for (lua, rhai) in [
        ("{ class = \"a\" }", "#{ class: \"a\" }"),
        ("{ type = \"\" }", "#{ type: \"\" }"),
        ("{ type = \"nope\" }", "#{ type: \"nope\" }"),
    ] {
        lua_error(&format!("return {lua}"));
        assert_eq!(shape(&rhai_node(rhai)), shape(&empty_flex()), "{rhai}");
        let lua_child = format!(r#"return {{ type = "flex", children = {{ {lua} }} }}"#);
        lua_error(&lua_child);
        let rhai_child = format!(r#"#{{ type: "flex", children: [{rhai}] }}"#);
        assert_eq!(shape(&rhai_node(&rhai_child)), shape(&empty_flex()));
    }
}

#[test]
fn test_both_engines_still_read_a_flex_with_an_explicit_type() {
    assert_same(
        r#"{ type = "flex", class = "a" }"#,
        r#"#{ type: "flex", class: "a" }"#,
    );
}

#[test]
fn test_both_engines_show_no_text_as_empty_text() {
    assert_same(r#"{ type = "text" }"#, r#"#{ type: "text" }"#);
    assert_eq!(
        shape(&lua_node(r#"return { type = "text" }"#)),
        shape(&empty_text())
    );
}

#[test]
fn test_both_engines_refuse_text_that_is_no_string_or_number() {
    for (lua, rhai, kind) in [("true", "true", "boolean"), ("{}", "[]", "table")] {
        let error = lua_error(&format!(r#"return {{ type = "text", text = {lua} }}"#));
        assert!(error.contains("expected a string or a number"), "{error}");
        assert!(error.contains(kind), "{error}");
        let node = rhai_node(&format!(r#"#{{ type: "text", text: {rhai} }}"#));
        assert_eq!(shape(&node), shape(&empty_flex()), "rhai text: {rhai}");
    }
    let unit = rhai_node(r#"#{ type: "text", text: () }"#);
    assert_eq!(shape(&unit), shape(&empty_flex()));
}

#[test]
fn test_both_engines_make_empty_text_of_a_refused_ui_text_value() {
    assert_eq!(
        shape(&lua_node("return ui.text(true)")),
        shape(&empty_text())
    );
    assert_eq!(shape(&rhai_node("ui.text(true)")), shape(&empty_text()));
    assert_eq!(
        shape(&lua_node(r#"return ui.text(true, "a")"#)),
        shape(&empty_text())
    );
    assert_eq!(
        shape(&rhai_node(r#"ui.text(true, "a")"#)),
        shape(&empty_text())
    );
}

#[test]
fn test_both_engines_read_containers_and_their_children() {
    assert_same(
        r#"{ type = "flex", class = "row", children = { { type = "rect" }, { type = "text", text = "a" } } }"#,
        r#"#{ type: "flex", class: "row", children: [#{ type: "rect" }, #{ type: "text", text: "a" }] }"#,
    );
    assert_same(
        r#"{ type = "grid", children = { { type = "rect" } } }"#,
        r#"#{ type: "grid", children: [#{ type: "rect" }] }"#,
    );
}

#[test]
fn test_both_engines_read_a_progress_bar() {
    assert_same(
        r#"{ type = "progress", value = 0.5, orientation = "vertical" }"#,
        r#"#{ type: "progress", value: 0.5, orientation: "vertical" }"#,
    );
}

#[test]
fn test_both_engines_read_the_orientation_in_any_case() {
    for name in ["Vertical", "VERTICAL"] {
        let (from_lua, from_rhai, logs) = render_both(
            &format!(r#"{{ type = "progress", value = 0.5, orientation = "{name}" }}"#),
            &format!(r#"#{{ type: "progress", value: 0.5, orientation: "{name}" }}"#),
        );
        assert!(logs.is_empty(), "{logs}");
        assert_eq!(shape(&from_lua), shape(&from_rhai), "{name}");
        let vertical =
            lua_node(r#"return { type = "progress", value = 0.5, orientation = "vertical" }"#);
        assert_eq!(shape(&from_lua), shape(&vertical), "{name}");
    }
}

#[test]
fn test_both_engines_read_the_orientation_argument_in_any_case() {
    let (from_lua, from_rhai, logs) = render_both(
        r#"ui.progress(0.5, "Vertical", "bar")"#,
        r#"ui.progress(0.5, "Vertical", "bar")"#,
    );
    assert!(logs.is_empty(), "{logs}");
    assert_eq!(shape(&from_lua), shape(&from_rhai));
    let vertical = lua_node(r#"return ui.progress(0.5, "vertical", "bar")"#);
    assert_eq!(shape(&from_lua), shape(&vertical));
}

#[test]
fn test_both_engines_make_an_unknown_orientation_horizontal_with_a_warning() {
    let (from_lua, from_rhai, logs) = render_both(
        r#"{ type = "progress", value = 0.5, orientation = "diagonal" }"#,
        r#"#{ type: "progress", value: 0.5, orientation: "diagonal" }"#,
    );
    assert_eq!(logs.matches("\"diagonal\"").count(), 2, "{logs}");
    assert!(logs.contains("WARN"), "{logs}");
    assert_eq!(shape(&from_lua), shape(&from_rhai));
    let default = lua_node(r#"return { type = "progress", value = 0.5 }"#);
    assert_eq!(shape(&from_lua), shape(&default));
}

#[test]
fn test_both_engines_make_an_unknown_orientation_argument_horizontal_with_a_warning() {
    let (from_lua, from_rhai, logs) = render_both(
        r#"ui.progress(0.5, "diagonal", "bar")"#,
        r#"ui.progress(0.5, "diagonal", "bar")"#,
    );
    assert_eq!(logs.matches("\"diagonal\"").count(), 2, "{logs}");
    assert_eq!(shape(&from_lua), shape(&from_rhai));
}

#[test]
fn test_both_engines_read_click_handlers_and_hover() {
    assert_same(
        r#"{ type = "rect", on_click = { right = { ScriptCall = "b" } }, on_hover = { Exec = "h" } }"#,
        r#"#{ type: "rect", on_click: #{ right: #{ ScriptCall: "b" } }, on_hover: #{ Exec: "h" } }"#,
    );
}

#[test]
fn test_both_engines_read_an_embedded_module() {
    assert_same(
        r#"{ type = "module", name = "clock", instance_id = "one", options = { format = "%H" } }"#,
        r#"#{ type: "module", name: "clock", instance_id: "one", options: #{ format: "%H" } }"#,
    );
}

#[test]
fn test_both_engines_read_a_tooltip() {
    assert_same(
        r#"{ type = "rect", tooltip = { type = "text", text = "tip" } }"#,
        r#"#{ type: "rect", tooltip: #{ type: "text", text: "tip" } }"#,
    );
}

/// What `sys.monitors` finds in a Lua state that lists a monitor `eDP-1` named `Left` and a focused
/// `DP-2` named `Right`, for the lookups of `lookups`, a Lua expression list.
fn lua_lookups(lookups: &str) -> String {
    let lua = api_state();
    let left = ScriptMonitorInfo::from_id(&MonitorId::new("eDP-1")).with_name("Left".to_string());
    let right = ScriptMonitorInfo::from_id(&MonitorId::new("DP-2"))
        .with_name("Right".to_string())
        .with_focused(MonitorFocus::Focused);
    let listed = lua
        .create_sequence_from([LuaMonitor(left), LuaMonitor(right.clone())])
        .unwrap();
    lua.globals().set("_raw_monitors", listed).unwrap();
    lua.globals()
        .set("_raw_focused_monitor", LuaMonitor(right))
        .unwrap();
    let script = format!("local function id(m) return m and m.id or 'none' end return {lookups}");
    lua.load(script).eval().unwrap()
}

/// What `sys.monitors` finds in the same monitors listed for Rhai, for the lookups of `lookups`.
fn rhai_lookups(lookups: &str) -> String {
    let body = format!(
        r#"let monitors = #{{ _list: [
               #{{ id: "eDP-1", name: "Left", is_focused: false }},
               #{{ id: "DP-2", name: "Right", is_focused: true }}] }};
           let id = |monitor| if monitor == () {{ "none" }} else {{ monitor.id }};
           ui.text({lookups})"#
    );
    rhai_text(&rhai_node(&body))
}

/// Asserts both engines answer the lookups `lua` and `rhai` the same way, and as `expected`.
fn assert_same_lookups(lua: &str, rhai: &str, expected: &str) {
    assert_eq!(lua_lookups(lua), expected, "lua: {lua}");
    assert_eq!(rhai_lookups(rhai), expected, "rhai: {rhai}");
}

#[test]
fn test_both_engines_find_a_monitor_by_id_and_by_name_apart() {
    assert_same_lookups(
        r#"id(sys.monitors.get("eDP-1")) .. "|" .. id(sys.monitors.get("Left"))
            .. "|" .. id(sys.monitors.by_name("Left")) .. "|" .. id(sys.monitors.by_name("eDP-1"))"#,
        r#"id.call(monitors.get("eDP-1")) + "|" + id.call(monitors.get("Left"))
            + "|" + id.call(monitors.by_name("Left")) + "|" + id.call(monitors.by_name("eDP-1"))"#,
        "eDP-1|none|eDP-1|none",
    );
}

#[test]
fn test_both_engines_match_exactly_and_find_nothing_for_an_unknown_monitor() {
    assert_same_lookups(
        r#"id(sys.monitors.get("edp-1")) .. "|" .. id(sys.monitors.by_name("left"))"#,
        r#"id.call(monitors.get("edp-1")) + "|" + id.call(monitors.by_name("left"))"#,
        "none|none",
    );
}

#[test]
fn test_both_engines_take_current_as_the_focused_monitor() {
    assert_same_lookups(
        r"id(sys.monitors.focused()) .. '|' .. id(sys.monitors.current())",
        r#"id.call(monitors.focused()) + "|" + id.call(monitors.current())"#,
        "DP-2|DP-2",
    );
}

#[test]
fn test_both_engines_list_no_monitor_before_the_first_refresh() {
    let lua: String = api_state()
        .load(r#"return #sys.monitors.all() .. "|" .. tostring(sys.monitors.get("a")) .. "|" .. tostring(sys.monitors.by_name("a")) .. "|" .. tostring(sys.monitors.current())"#)
        .eval()
        .unwrap();
    let rhai = rhai_text(&rhai_node(
        r#"ui.text(`${sys.monitors.all().len()}|${sys.monitors.get("a")}|${sys.monitors.by_name("a")}|${sys.monitors.current()}`)"#,
    ));
    assert_eq!(lua, "0|nil|nil|nil");
    assert_eq!(rhai, "0|||");
}

#[test]
fn test_both_engines_read_an_on_scroll_handler() {
    assert_same(
        r#"{ type = "rect", on_scroll = { ScriptCall = "s" } }"#,
        r#"#{ type: "rect", on_scroll: #{ ScriptCall: "s" } }"#,
    );
    let node = lua_node(r#"return { type = "rect", on_scroll = ui.action.call("s") }"#);
    assert!(node.on_scroll().is_some());
    let plain = lua_node(r#"return { type = "rect" }"#);
    assert!(plain.on_scroll().is_none());
}
