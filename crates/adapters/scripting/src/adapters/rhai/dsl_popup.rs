//! `sys.popup` for Rhai scripts.
use crate::adapters::shared::popup::{PopupState, monitor_rejected_message};
use rhai::{Dynamic, Engine, EvalAltResult};

/// The `_ns` of the `sys.popup` map, which tells its calls from those of any other map.
pub(super) const POPUP_NAMESPACE: &str = "sys.popup";

/// What a registered `sys.popup` call returns.
type PopupResult<T> = Result<T, Box<EvalAltResult>>;

/// Registers `toggle(monitor)`, `close(monitor)`, `is_open(monitor)` and `any_open()` for the
/// `sys.popup` map, keeping in `popups` the monitors the module shows its popup on.
pub(super) fn register_rhai_popup(engine: &mut Engine, popups: &PopupState) {
    register_change(engine, popups, ("toggle", PopupState::toggle));
    register_change(engine, popups, ("close", PopupState::close));
    let state = popups.clone();
    engine.register_fn(
        "is_open",
        move |target: rhai::Map, monitor: Dynamic| -> PopupResult<bool> {
            check_namespace("is_open", &target)?;
            let monitor = popup_monitor("is_open", &monitor)?;
            Ok(monitor.is_some_and(|monitor| state.is_open(&monitor)))
        },
    );
    let state = popups.clone();
    engine.register_fn("any_open", move |target: rhai::Map| -> PopupResult<bool> {
        check_namespace("any_open", &target)?;
        Ok(state.any_open())
    });
}

/// Registers `name`, which applies `change` to the monitor it is given and does nothing for none.
fn register_change(
    engine: &mut Engine,
    popups: &PopupState,
    (name, change): (&'static str, fn(&PopupState, &str)),
) {
    let state = popups.clone();
    engine.register_fn(
        name,
        move |target: rhai::Map, monitor: Dynamic| -> PopupResult<()> {
            check_namespace(name, &target)?;
            if let Some(monitor) = popup_monitor(name, &monitor)? {
                change(&state, &monitor);
            }
            Ok(())
        },
    );
}

/// Fails unless `target` is the `sys.popup` map rather than any other map.
fn check_namespace(function: &str, target: &rhai::Map) -> PopupResult<()> {
    let namespace = target
        .get("_ns")
        .and_then(|value| value.clone().try_cast::<String>());
    if namespace.as_deref() == Some(POPUP_NAMESPACE) {
        Ok(())
    } else {
        Err(format!("{function} is only defined on sys.popup").into())
    }
}

/// The id of the monitor a script passed to `sys.popup.<function>`: a string is the id, a
/// monitor map gives its `id`, and `()` is no monitor.
fn popup_monitor(function: &str, value: &Dynamic) -> PopupResult<Option<String>> {
    if value.is_unit() {
        return Ok(None);
    }
    let id = value.clone().try_cast::<rhai::Map>().map_or_else(
        || value.clone().into_string().ok(),
        |monitor| {
            monitor
                .get("id")
                .and_then(|id| id.clone().into_string().ok())
        },
    );
    id.map(Some)
        .ok_or_else(|| monitor_rejected_message(function).into())
}
