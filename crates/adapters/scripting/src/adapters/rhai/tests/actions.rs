//! The actions, `sys` functions and script helpers a Rhai script calls.
use super::support::{init_module, plain_call_error, render_body, text_of};
use crate::adapters::test_support::{file_appears, marker_path};
use cranky_events::core::PointerButton;
use cranky_events::state::systray::{SystrayActionName, SystrayId};
use cranky_module_runtime::ports::AnyModulePort;
use cranky_primitives::FunctionName;
use cranky_render::vdom::domain::UiAction;

fn systray(id: &str, action: &str) -> UiAction {
    UiAction::SystrayAction {
        id: SystrayId::new(id),
        action: SystrayActionName::parse_str(action),
        pos: None,
    }
}

/// The action bound to the left button of a text node whose `on_click` is `expression`.
fn click_action_of(expression: &str) -> UiAction {
    let node = render_body(&format!(
        r#"ui.text(#{{ text: "t", on_click: {expression} }})"#
    ));
    let handlers = node.on_click().expect("handlers expected");
    handlers
        .get(PointerButton::Left)
        .expect("left action expected")
        .clone()
}

#[test]
fn test_rhai_systray_action_takes_a_string_or_integer_id_and_defaults_to_primary() {
    for (expression, expected) in [
        (
            r#"ui.action.systray("app", "Secondary")"#,
            systray("app", "Secondary"),
        ),
        (r#"ui.action.systray("app")"#, systray("app", "Primary")),
        (
            r#"ui.action.systray(7, "Activate")"#,
            systray("7", "Activate"),
        ),
        ("ui.action.systray(7)", systray("7", "Primary")),
    ] {
        assert_eq!(click_action_of(expression), expected, "{expression}");
    }
}

#[test]
fn test_rhai_every_script_call_alias_builds_a_script_call() {
    // `call` names the method Rhai calls function pointers with, so `ui.action.call` never
    // reaches the alias registered under that name.
    for alias in ["script_call", "call_script", "func"] {
        assert_eq!(
            click_action_of(&format!(r#"ui.action.{alias}("go")"#)),
            UiAction::ScriptCall(FunctionName::new("go").into()),
            "{alias}"
        );
    }
}

#[test]
fn test_rhai_exec_outside_ui_action_runs_the_command() {
    for call in ["sys.exec", "exec"] {
        let marker = marker_path("rhai-exec");
        let node = render_body(&format!(
            r#"let result = {call}("echo ok > '{}'"); ui.text(type_of(result))"#,
            marker.display()
        ));
        assert_eq!(text_of(&node), "()", "{call}");
        assert!(file_appears(&marker), "{call} never ran the command");
    }
}

#[test]
fn test_rhai_assert_passes_on_true_and_fails_with_its_message() {
    let mut module = init_module(
        "asserts",
        r#"fn pass(ctx) { assert(true); assert(true, "unused"); }
           fn bare(ctx) { assert(false); }
           fn message(ctx) { assert(false, "custom"); }"#,
    );
    assert!(module.call_function(&FunctionName::new("pass")).is_ok());
    let bare = plain_call_error(&mut module, "bare");
    assert!(bare.contains("Assertion failed in Rhai script"), "{bare}");
    assert!(!bare.contains("Assertion failed in Rhai script:"), "{bare}");
    let message = plain_call_error(&mut module, "message");
    assert!(
        message.contains("Assertion failed in Rhai script: custom"),
        "{message}"
    );
}

#[test]
fn test_rhai_a_value_that_cannot_be_bound_is_an_error_when_the_action_is_built() {
    for (value, reason) in [
        ("|| 1", "function"),
        ("1.0 / 0.0", "finite"),
        ("'c'", "value"),
    ] {
        for alias in ["script_call", "call_script", "func"] {
            let source = format!(r#"fn bad(ctx) {{ ui.action.{alias}("f", {value}); }}"#);
            let mut module = init_module("bad_bind", &source);
            let message = plain_call_error(&mut module, "bad");
            assert!(message.contains(reason), "{alias} {value}: {message}");
        }
    }
}

#[test]
fn test_rhai_positional_values_stop_at_six_but_the_array_forms_do_not() {
    let source = r#"fn six(ctx) { ui.action.script_call("f", 1, 2, 3, 4, 5, 6); }
                    fn seven(ctx) { ui.action.script_call("f", 1, 2, 3, 4, 5, 6, 7); }
                    fn many(ctx) { ui.action.func_with("f", [1, 2, 3, 4, 5, 6, 7, 8]); }"#;
    let mut module = init_module("arity", source);
    let six = module.call_function(&FunctionName::new("six"));
    assert!(six.is_ok(), "{six:?}");
    let message = plain_call_error(&mut module, "seven");
    assert!(message.contains("script_call"), "{message}");
    let many = module.call_function(&FunctionName::new("many"));
    assert!(many.is_ok(), "{many:?}");
}

/// `ui.action.call` with bound values is not bindable in Rhai: the parser reads `object.call(...)`
/// as calling a function pointer, so it never reaches a registered function.
#[test]
fn test_rhai_ui_action_call_with_bound_values_is_not_available() {
    let source = r#"fn bad(ctx) { ui.action.call("f", 1); }"#;
    let mut module = init_module("call_bound", source);
    let message = plain_call_error(&mut module, "bad");
    assert!(!message.is_empty(), "{message}");
}
