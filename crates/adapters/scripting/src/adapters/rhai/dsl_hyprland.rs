//! `ui.action.hyprland` for Rhai scripts: click actions that send a dispatcher to Hyprland with
//! its argument as data, never through a shell.
use cranky_events::state::workspaces::HyprlandDispatch;
use rhai::{Dynamic, Engine, EvalAltResult};

/// The `_ns` of the `ui.action.hyprland` map, which tells its calls from those of any other map.
pub(super) const HYPRLAND_NAMESPACE: &str = "ui.action.hyprland";

/// Registers `toggle_special(name)` and `focus_workspace(id)` for the `ui.action.hyprland` map.
pub(super) fn register_rhai_hyprland(engine: &mut Engine) {
    engine.register_fn(
        "toggle_special",
        |target: rhai::Map, name: String| -> Result<Dynamic, Box<EvalAltResult>> {
            action(&target, &HyprlandDispatch::ToggleSpecial(name))
        },
    );
    engine.register_fn(
        "focus_workspace",
        |target: rhai::Map, id: i64| -> Result<Dynamic, Box<EvalAltResult>> {
            let number =
                i32::try_from(id).map_err(|_| format!("workspace id {id} is out of range"))?;
            action(&target, &HyprlandDispatch::FocusWorkspace(number))
        },
    );
}

/// The action sending `dispatch`, when `target` is the `ui.action.hyprland` map.
fn action(target: &rhai::Map, dispatch: &HyprlandDispatch) -> Result<Dynamic, Box<EvalAltResult>> {
    let is_hyprland = target
        .get("_ns")
        .and_then(|value| value.clone().try_cast::<String>())
        .as_deref()
        == Some(HYPRLAND_NAMESPACE);
    if !is_hyprland {
        return Err("this function is only defined on ui.action.hyprland".into());
    }
    let mut action = rhai::Map::new();
    action.insert("Hyprland".into(), rhai::serde::to_dynamic(dispatch)?);
    Ok(Dynamic::from(action))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `script` evaluates to with the hyprland functions registered and `hyprland` bound to
    /// a map whose `_ns` is `namespace`.
    fn eval(namespace: &str, script: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        let mut engine = Engine::new();
        register_rhai_hyprland(&mut engine);
        let mut map = rhai::Map::new();
        map.insert("_ns".into(), Dynamic::from(namespace.to_string()));
        let mut scope = rhai::Scope::new();
        scope.push("hyprland", map);
        engine.eval_with_scope(&mut scope, script)
    }

    #[test]
    fn a_workspace_number_out_of_range_is_a_script_error() {
        let error = eval(HYPRLAND_NAMESPACE, "hyprland.focus_workspace(1 << 40)").unwrap_err();
        assert!(error.to_string().contains("out of range"), "{error}");
    }

    #[test]
    fn the_functions_are_refused_on_any_other_map() {
        let error = eval("sys", r#"hyprland.toggle_special("x")"#).unwrap_err();
        assert!(error.to_string().contains("ui.action.hyprland"), "{error}");
    }
}
