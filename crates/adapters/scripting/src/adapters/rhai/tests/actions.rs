//! The actions, `sys` functions and script helpers a Rhai script calls.
use super::support::{call_error, init_module, render_body, text_of};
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
        r#"fn pass() { assert(true); assert(true, "unused"); }
           fn bare() { assert(false); }
           fn message() { assert(false, "custom"); }"#,
    );
    assert!(module.call_function(&FunctionName::new("pass")).is_ok());
    let bare = call_error(&mut module, "bare", &[]);
    assert!(bare.contains("Assertion failed in Rhai script"), "{bare}");
    assert!(!bare.contains("Assertion failed in Rhai script:"), "{bare}");
    let message = call_error(&mut module, "message", &[]);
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
            let source = format!(r#"fn bad() {{ ui.action.{alias}("f", {value}); }}"#);
            let mut module = init_module("bad_bind", &source);
            let message = call_error(&mut module, "bad", &[]);
            assert!(message.contains(reason), "{alias} {value}: {message}");
        }
    }
}

#[test]
fn test_rhai_up_to_six_values_can_be_bound() {
    let source = r#"fn six() { ui.action.script_call("f", 1, 2, 3, 4, 5, 6); }
                    fn seven() { ui.action.script_call("f", 1, 2, 3, 4, 5, 6, 7); }"#;
    let mut module = init_module("arity", source);
    let six = module.call_function(&FunctionName::new("six"));
    assert!(six.is_ok(), "{six:?}");
    let message = call_error(&mut module, "seven", &[]);
    assert!(message.contains("script_call"), "{message}");
}
