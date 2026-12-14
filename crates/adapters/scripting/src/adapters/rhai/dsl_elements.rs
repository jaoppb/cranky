//! Registers the `ui` element constructors of a Rhai script.
//!
//! These are the containers, leaves, module aliases, popup and panel, and the `ui.action`
//! constructors (`exec`, script calls, systray actions).
use super::bound_value::to_script_value;
use super::dsl_leaf::register_rhai_leaf_elements;
use super::helpers::with_type;
use crate::adapters::shared::sys::run_shell_command;
use rhai::{Dynamic, Engine, EvalAltResult};

macro_rules! register_container_elements {
    ($engine:expr, $($name:literal),*) => {
        $(
            $engine.register_fn($name, |_target: rhai::Map, children: rhai::Array| -> rhai::Map {
                let mut element = rhai::Map::new();
                element.insert("type".into(), Dynamic::from($name));
                element.insert("children".into(), Dynamic::from(children));
                element
            });
            $engine.register_fn($name, |_target: rhai::Map, mut props: rhai::Map| -> rhai::Map {
                props.insert("type".into(), Dynamic::from($name));
                props
            });
            $engine.register_fn($name, |_target: rhai::Map| -> rhai::Map {
                let mut element = rhai::Map::new();
                element.insert("type".into(), Dynamic::from($name));
                element.insert("children".into(), Dynamic::from(rhai::Array::new()));
                element
            });
        )*
    };
}

fn register_rhai_flex_and_grid(engine: &mut Engine) {
    register_container_elements!(engine, "flex", "grid");
}

/// Registers `ui.module` and its aliases, each taking props, a module name, or a name and a
/// class.
fn register_rhai_module_aliases(engine: &mut Engine) {
    for fn_name in ["module", "widget", "load_module", "mod_element"] {
        engine.register_fn(fn_name, |_target: rhai::Map, props: rhai::Map| {
            with_type(props, "module")
        });
        engine.register_fn(fn_name, |_target: rhai::Map, name: String| {
            module_element(name, None)
        });
        engine.register_fn(
            fn_name,
            |_target: rhai::Map, name: String, class: String| module_element(name, Some(class)),
        );
    }
}

/// The element embedding the module `name`, with `class` when given.
fn module_element(name: String, class: Option<String>) -> rhai::Map {
    let mut element = rhai::Map::new();
    element.insert("type".into(), Dynamic::from("module"));
    element.insert("name".into(), Dynamic::from(name));
    if let Some(class) = class {
        element.insert("class".into(), Dynamic::from(class));
    }
    element
}

/// Registers `ui.popup(props)` and `ui.panel(props)`, also callable without `ui`.
fn register_rhai_popup_and_panel(engine: &mut Engine) {
    engine.register_fn("popup", |_target: rhai::Map, props: rhai::Map| {
        with_type(props, "popup")
    });
    engine.register_fn("panel", |_target: rhai::Map, props: rhai::Map| {
        with_type(props, "panel")
    });
    engine.register_fn("popup", |props: rhai::Map| with_type(props, "popup"));
    engine.register_fn("panel", |props: rhai::Map| with_type(props, "panel"));
}

pub(super) fn register_rhai_ui_elements(engine: &mut Engine) {
    register_rhai_flex_and_grid(engine);
    register_rhai_leaf_elements(engine);
    register_rhai_module_aliases(engine);
    register_rhai_popup_and_panel(engine);
}

macro_rules! register_script_call_aliases {
    ($engine:expr, $($name:literal),*) => {
        $(
            $engine.register_fn($name, |_target: rhai::Map, func_name: String| -> rhai::Map {
                let mut action_map = rhai::Map::new();
                action_map.insert("ScriptCall".into(), Dynamic::from(func_name));
                action_map
            });
        )*
    };
}

/// The action calling `func_name` with `bound` as its first arguments, or the error of the value
/// that cannot be bound.
fn bound_call(func_name: String, bound: &[Dynamic]) -> Result<rhai::Map, Box<EvalAltResult>> {
    let values = bound
        .iter()
        .map(to_script_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    let mut call = rhai::Map::new();
    call.insert("function".into(), Dynamic::from(func_name));
    call.insert("args".into(), rhai::serde::to_dynamic(&values)?);
    let mut action_map = rhai::Map::new();
    action_map.insert("ScriptCall".into(), Dynamic::from(call));
    Ok(action_map)
}

macro_rules! register_bound_call {
    ($engine:expr, $name:expr, $($arg:ident),+) => {
        $engine.register_fn(
            $name,
            |_target: rhai::Map, func: String, $($arg: Dynamic),+| bound_call(func, &[$($arg),+]),
        );
    };
}

/// Registers `name(func_name, value, ...)` for one to six bound values, as Rhai has no variadics.
/// Not for `call`: Rhai reads `object.call(...)` as calling a function pointer.
fn register_bound_script_calls(engine: &mut Engine, name: &str) {
    register_bound_call!(engine, name, first);
    register_bound_call!(engine, name, first, second);
    register_bound_call!(engine, name, first, second, third);
    register_bound_call!(engine, name, first, second, third, fourth);
    register_bound_call!(engine, name, first, second, third, fourth, fifth);
    register_bound_call!(engine, name, first, second, third, fourth, fifth, sixth);
}

/// Registers `name(func_name, values)`, where the array `values` is the whole list of bound
/// values, so it has no limit; one list to bind is written `name(func_name, [[...]])`.
fn register_bound_script_calls_with(engine: &mut Engine, name: &str) {
    engine.register_fn(
        name,
        |_target: rhai::Map, func: String, values: rhai::Array| bound_call(func, &values),
    );
}

pub(super) fn register_rhai_ui_actions(engine: &mut Engine) {
    engine.register_fn("exec", |target: rhai::Map, cmd: String| {
        exec_action_or_command(&target, cmd)
    });

    register_script_call_aliases!(engine, "script_call", "call_script", "func", "call");
    for name in ["script_call", "call_script", "func"] {
        register_bound_script_calls(engine, name);
    }
    for name in ["script_call_with", "call_script_with", "func_with"] {
        register_bound_script_calls_with(engine, name);
    }

    register_rhai_systray_actions(engine);
}

/// `ui.action.exec(cmd)`: the action running `cmd`. On any other `target`, such as `sys`, `cmd`
/// starts at once with `sh -c`, a failed start ignored, and the call returns unit.
fn exec_action_or_command(target: &rhai::Map, cmd: String) -> Dynamic {
    let is_action = target
        .get("_ns")
        .and_then(|value| value.clone().try_cast::<String>())
        .as_deref()
        == Some("ui.action");
    if is_action {
        let mut action_map = rhai::Map::new();
        action_map.insert("Exec".into(), Dynamic::from(cmd));
        return Dynamic::from(action_map);
    }
    run_shell_command(&cmd);
    Dynamic::UNIT
}

/// Registers `ui.action.systray(id)` and `ui.action.systray(id, action)`, with a string or
/// integer `id` and `"Primary"` when no action is given.
fn register_rhai_systray_actions(engine: &mut Engine) {
    engine.register_fn(
        "systray",
        |_target: rhai::Map, id: String, action: String| systray_action(id, action),
    );
    engine.register_fn("systray", |_target: rhai::Map, id: String| {
        systray_action(id, "Primary".to_string())
    });
    engine.register_fn("systray", |_target: rhai::Map, id: i64, action: String| {
        systray_action(id.to_string(), action)
    });
    engine.register_fn("systray", |_target: rhai::Map, id: i64| {
        systray_action(id.to_string(), "Primary".to_string())
    });
}

/// The action asking tray item `id` for `action`.
fn systray_action(id: String, action: String) -> rhai::Map {
    let mut inner = rhai::Map::new();
    inner.insert("id".into(), Dynamic::from(id));
    inner.insert("action".into(), Dynamic::from(action));
    let mut action_map = rhai::Map::new();
    action_map.insert("SystrayAction".into(), Dynamic::from(inner));
    action_map
}
