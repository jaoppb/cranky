//! `ui.action.hyprland`, written in Lua and in Rhai, becomes the same typed action, carrying a
//! workspace name with quotes and backslashes exactly as given.
use crate::adapters::lua::tests::support::{eval_node as lua_node, eval_node_error};
use crate::adapters::rhai::tests::support::render_body as rhai_node;
use cranky_events::core::PointerButton;
use cranky_events::state::workspaces::HyprlandDispatch;
use cranky_render::vdom::domain::{UiAction, VNode};

/// The left-click action of `node`.
fn click_of(node: &VNode) -> UiAction {
    let handlers = node.on_click().expect("a click handler");
    handlers
        .get(PointerButton::Left)
        .cloned()
        .expect("a left click")
}

/// The action the Lua call `lua` and the Rhai call `rhai` make, after asserting they agree.
fn same_action(lua: &str, rhai: &str) -> UiAction {
    let from_lua = click_of(&lua_node(&format!(
        r#"return ui.text({{ text = "t", on_click = ui.action.hyprland.{lua} }})"#
    )));
    let from_rhai = click_of(&rhai_node(&format!(
        r#"ui.text(#{{ text: "t", on_click: ui.action.hyprland.{rhai} }})"#
    )));
    assert_eq!(from_lua, from_rhai, "{lua} vs {rhai}");
    from_lua
}

#[test]
fn both_engines_toggle_a_special_workspace_named_with_quotes_verbatim() {
    let action = same_action(
        r#"toggle_special("it's \"odd\" \\ one")"#,
        r#"toggle_special("it's \"odd\" \\ one")"#,
    );
    let expected = HyprlandDispatch::ToggleSpecial(r#"it's "odd" \ one"#.into());
    assert_eq!(action, UiAction::Hyprland(expected));
}

#[test]
fn both_engines_focus_a_workspace_by_number() {
    let action = same_action("focus_workspace(7)", "focus_workspace(7)");
    assert_eq!(
        action,
        UiAction::Hyprland(HyprlandDispatch::FocusWorkspace(7))
    );
}

#[test]
fn lua_refuses_a_workspace_number_out_of_range() {
    let error = eval_node_error(
        r#"return ui.text({ text = "t", on_click = ui.action.hyprland.focus_workspace(2^40) })"#,
    );
    assert!(error.contains("focus_workspace"), "{error}");
}
