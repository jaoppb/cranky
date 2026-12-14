//! `ui.action.call` with values bound to it, written in Lua and in Rhai, becomes the same action:
//! the two engines convert the values by different code.
use crate::adapters::lua::tests::support::eval_node as lua_node;
use crate::adapters::rhai::tests::support::render_body as rhai_node;
use cranky_events::core::PointerButton;
use cranky_render::vdom::domain::{ScriptCall, ScriptNumber, ScriptValue, UiAction, VNode};
use std::collections::BTreeMap;

/// The call the left click of `node` makes.
fn call_of(node: &VNode) -> ScriptCall {
    let handlers = node.on_click().expect("a click handler");
    match handlers.get(PointerButton::Left) {
        Some(UiAction::ScriptCall(call)) => call.clone(),
        other => panic!("expected a script call, got {other:?}"),
    }
}

/// The call made by the Lua arguments `lua` and the Rhai arguments `rhai`, after asserting the
/// engines agree on it; Rhai builds it with each of the aliases (not `call`, which Rhai reads as
/// calling a function pointer when it is written as a method).
fn same_call(lua: &str, rhai: &str) -> ScriptCall {
    let from_lua = call_of(&lua_node(&format!(
        r#"return ui.text({{ text = "t", on_click = ui.action.call({lua}) }})"#
    )));
    for alias in ["script_call", "call_script", "func"] {
        let from_rhai = call_of(&rhai_node(&format!(
            r#"ui.text(#{{ text: "t", on_click: ui.action.{alias}({rhai}) }})"#
        )));
        assert_eq!(from_lua, from_rhai, "{lua} vs {alias}({rhai})");
    }
    from_lua
}

fn number(value: f64) -> ScriptValue {
    ScriptValue::Number(ScriptNumber::new(value).expect("finite"))
}

#[test]
fn a_call_without_bound_values_is_the_plain_call_in_both_engines() {
    let call = same_call(r#""step""#, r#""step""#);
    assert_eq!(call.function().as_str(), "step");
    assert_eq!(call.bound(), []);
}

#[test]
fn both_engines_bind_every_kind_of_value_in_the_order_given() {
    let call = same_call(
        r#""pick", "DP-1", 2, 1.5, true, { 1, "b" }, { key = "v" }"#,
        r#""pick", "DP-1", 2, 1.5, true, [1, "b"], #{ key: "v" }"#,
    );
    assert_eq!(call.function().as_str(), "pick");
    let expected = [
        ScriptValue::Text("DP-1".to_owned()),
        ScriptValue::Integer(2),
        number(1.5),
        ScriptValue::Bool(true),
        ScriptValue::List(vec![
            ScriptValue::Integer(1),
            ScriptValue::Text("b".to_owned()),
        ]),
        ScriptValue::Map(BTreeMap::from([(
            "key".to_owned(),
            ScriptValue::Text("v".to_owned()),
        )])),
    ];
    assert_eq!(call.bound(), expected);
}

#[test]
fn both_engines_keep_the_position_of_a_nil() {
    let call = same_call(r#""f", nil, 3, nil"#, r#""f", (), 3, ()"#);
    assert_eq!(
        call.bound(),
        [ScriptValue::Nil, ScriptValue::Integer(3), ScriptValue::Nil]
    );
}

#[test]
fn both_engines_nest_lists_and_maps() {
    let call = same_call(
        r#""f", { { 1 }, { inner = { true } } }"#,
        r#""f", [[1], #{ inner: [true] }]"#,
    );
    let inner = ScriptValue::Map(BTreeMap::from([(
        "inner".to_owned(),
        ScriptValue::List(vec![ScriptValue::Bool(true)]),
    )]));
    let expected = ScriptValue::List(vec![
        ScriptValue::List(vec![ScriptValue::Integer(1)]),
        inner,
    ]);
    assert_eq!(call.bound(), [expected]);
}

#[test]
fn an_empty_table_and_an_empty_array_are_both_an_empty_list() {
    let call = same_call(r#""f", {}"#, r#""f", []"#);
    assert_eq!(call.bound(), [ScriptValue::List(Vec::new())]);
}

#[test]
fn both_engines_keep_integers_and_floats_apart() {
    let call = same_call(r#""f", 3, 3.0, { 4 }"#, r#""f", 3, 3.0, [4]"#);
    assert_eq!(
        call.bound(),
        [
            ScriptValue::Integer(3),
            number(3.0),
            ScriptValue::List(vec![ScriptValue::Integer(4)]),
        ]
    );
}

#[test]
fn both_engines_bind_more_than_six_values_in_order() {
    let lua = call_of(&lua_node(
        r#"return ui.text({ text = "t", on_click = ui.action.call("f", 1, 2, 3, 4, 5, 6, 7, 8) })"#,
    ));
    for alias in ["script_call_with", "call_script_with", "func_with"] {
        let rhai = call_of(&rhai_node(&format!(
            r#"ui.text(#{{ text: "t", on_click: ui.action.{alias}("f", [1, 2, 3, 4, 5, 6, 7, 8]) }})"#
        )));
        assert_eq!(lua, rhai, "{alias}");
    }
    let expected: Vec<ScriptValue> = (1..=8).map(ScriptValue::Integer).collect();
    assert_eq!(lua.bound(), expected);
}

#[test]
fn the_array_form_binds_one_list_only_when_it_is_nested() {
    let call = call_of(&rhai_node(
        r#"ui.text(#{ text: "t", on_click: ui.action.script_call_with("f", [[1, 2]]) })"#,
    ));
    let list = ScriptValue::List(vec![ScriptValue::Integer(1), ScriptValue::Integer(2)]);
    assert_eq!(call.bound(), [list]);
}
