//! The same element shapes, written as a Lua table and as a Rhai map, become the same node: the
//! two engines read a script's output by different code, and these cases keep them from drifting.
use crate::adapters::lua::tests::support::eval_node as lua_node;
use crate::adapters::rhai::tests::support::render_body as rhai_node;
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
