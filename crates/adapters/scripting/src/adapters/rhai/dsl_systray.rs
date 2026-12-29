//! `ui.action.systray_menu` and `sys.systray` for Rhai scripts.
use super::dsl_notifications::argument;
use crate::adapters::shared::notifications::Argument;
use crate::adapters::shared::systray_menu::{MenuOutbox, menu_request};
use rhai::{Dynamic, Engine, EvalAltResult};

/// The `_ns` of the `sys.systray` map, which tells its calls from those of any other map.
pub(super) const SYSTRAY_NAMESPACE: &str = "sys.systray";

/// Registers `systray_menu(verb [, id])` for `ui.action`, which builds a click action, and
/// `sys.systray.close_menu()`, which queues the request in `outbox`.
pub(super) fn register_rhai_systray_menu(engine: &mut Engine, outbox: &MenuOutbox) {
    engine.register_fn("systray_menu", |target: rhai::Map, verb: &str| {
        action(&target, verb, &[])
    });
    engine.register_fn(
        "systray_menu",
        |target: rhai::Map, verb: &str, id: Dynamic| action(&target, verb, &[argument(&id)]),
    );
    let queue = outbox.clone();
    engine.register_fn("close_menu", move |target: &mut rhai::Map| {
        close_menu(target, &queue)
    });
}

/// The action asking for `verb`, when `target` is the `ui.action` map.
fn action(
    target: &rhai::Map,
    verb: &str,
    arguments: &[Argument],
) -> Result<Dynamic, Box<EvalAltResult>> {
    if namespace(target).as_deref() != Some("ui.action") {
        return Err("systray_menu is only defined on ui.action".into());
    }
    let request = menu_request(verb, arguments)?;
    let mut action = rhai::Map::new();
    action.insert("SystrayMenu".into(), rhai::serde::to_dynamic(request)?);
    Ok(Dynamic::from(action))
}

fn close_menu(target: &rhai::Map, outbox: &MenuOutbox) -> Result<(), Box<EvalAltResult>> {
    if namespace(target).as_deref() != Some(SYSTRAY_NAMESPACE) {
        return Err("close_menu is only defined on sys.systray".into());
    }
    outbox.close();
    Ok(())
}

/// The `_ns` of `target`, if it has one.
fn namespace(target: &rhai::Map) -> Option<String> {
    target
        .get("_ns")
        .and_then(|value| value.clone().try_cast::<String>())
}
