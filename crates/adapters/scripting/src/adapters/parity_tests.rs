//! The same element shapes, written as a Lua table and as a Rhai map, become the same node: the
//! two engines read a script's output by different code, and these cases keep them from drifting.
use crate::adapters::lua::LuaMonitor;
use crate::adapters::lua::tests::support::{
    api_state, eval_node as lua_node, eval_node_error as lua_error,
};
use crate::adapters::rhai::tests::support::{render_body as rhai_node, text_of as rhai_text};
use crate::adapters::shared::render::{empty_flex, empty_text};
use cranky_primitives::{MonitorFocus, MonitorId, ScriptMonitorInfo};
use cranky_render::vdom::domain::VNode;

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
