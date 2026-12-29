//! `ui.action.notifications` and `sys.notifications` for Rhai scripts.
use crate::adapters::shared::notifications::{Argument, NotificationOutbox, action_request};
use cranky_primitives::numeric::i64_to_f64;
use rhai::{Dynamic, Engine, EvalAltResult};

/// The `_ns` of the `sys.notifications` map, which tells its calls from those of any other map.
pub(super) const NOTIFICATIONS_NAMESPACE: &str = "sys.notifications";

/// The functions of `sys.notifications` that no other map has; `clear` is apart.
const OWN_VERBS: [&str; 5] = ["dismiss", "set_dnd", "toggle_dnd", "mark_read", "invoke"];

type Queued = Result<(), Box<EvalAltResult>>;

/// Registers `notifications(verb [, id [, key]])` for `ui.action`, which builds a click action, and the
/// functions of `sys.notifications`, which queue the request in `outbox`.
pub(super) fn register_rhai_notifications(engine: &mut Engine, outbox: &NotificationOutbox) {
    register_actions(engine);
    for verb in OWN_VERBS {
        register_own_verb(engine, outbox, verb);
    }
    register_clear(engine, outbox);
}

fn register_actions(engine: &mut Engine) {
    engine.register_fn("notifications", |target: rhai::Map, verb: &str| {
        action(&target, verb, &[])
    });
    engine.register_fn(
        "notifications",
        |target: rhai::Map, verb: &str, id: Dynamic| action(&target, verb, &[argument(&id)]),
    );
    engine.register_fn(
        "notifications",
        |target: rhai::Map, verb: &str, id: Dynamic, key: Dynamic| {
            action(&target, verb, &[argument(&id), argument(&key)])
        },
    );
}

/// The action asking for `verb`, when `target` is the `ui.action` map.
fn action(
    target: &rhai::Map,
    verb: &str,
    arguments: &[Argument],
) -> Result<Dynamic, Box<EvalAltResult>> {
    if namespace(target).as_deref() != Some("ui.action") {
        return Err("notifications is only defined on ui.action".into());
    }
    let request = action_request(verb, arguments)?;
    let mut action = rhai::Map::new();
    action.insert("Notifications".into(), rhai::serde::to_dynamic(request)?);
    Ok(Dynamic::from(action))
}

fn register_own_verb(engine: &mut Engine, outbox: &NotificationOutbox, verb: &'static str) {
    let queue = outbox.clone();
    engine.register_fn(verb, move |target: &mut rhai::Map| -> Queued {
        push(target, &queue, (verb, &[]))
    });
    let queue = outbox.clone();
    engine.register_fn(
        verb,
        move |target: &mut rhai::Map, value: Dynamic| -> Queued {
            push(target, &queue, (verb, &[argument(&value)]))
        },
    );
    register_two_arguments(engine, outbox, verb);
}

/// The call of `verb` with two arguments, which only `invoke` takes.
fn register_two_arguments(engine: &mut Engine, outbox: &NotificationOutbox, verb: &'static str) {
    let queue = outbox.clone();
    engine.register_fn(
        verb,
        move |target: &mut rhai::Map, id: Dynamic, key: Dynamic| -> Queued {
            push(target, &queue, (verb, &[argument(&id), argument(&key)]))
        },
    );
}

/// `clear` is also how a script empties a map of its own, which this takes the place of, so any
/// map but `sys.notifications` is still emptied.
fn register_clear(engine: &mut Engine, outbox: &NotificationOutbox) {
    let queue = outbox.clone();
    engine.register_fn("clear", move |target: &mut rhai::Map| -> Queued {
        if namespace(target).as_deref() != Some(NOTIFICATIONS_NAMESPACE) {
            target.clear();
            return Ok(());
        }
        push(target, &queue, ("clear", &[]))
    });
    let queue = outbox.clone();
    engine.register_fn(
        "clear",
        move |target: &mut rhai::Map, value: Dynamic| -> Queued {
            push(target, &queue, ("clear", &[argument(&value)]))
        },
    );
}

fn push(
    target: &rhai::Map,
    outbox: &NotificationOutbox,
    (verb, arguments): (&str, &[Argument]),
) -> Queued {
    if namespace(target).as_deref() != Some(NOTIFICATIONS_NAMESPACE) {
        return Err("this function is only defined on sys.notifications".into());
    }
    Ok(outbox.push(verb, arguments)?)
}

/// The `_ns` of `target`, if it has one.
fn namespace(target: &rhai::Map) -> Option<String> {
    target
        .get("_ns")
        .and_then(|value| value.clone().try_cast::<String>())
}

/// What `value` is to the verbs; a string is not read as a number.
pub(super) fn argument(value: &Dynamic) -> Argument {
    if value.is_unit() {
        return Argument::Nothing;
    }
    if let Ok(whole) = value.as_int() {
        return Argument::Number(i64_to_f64(whole));
    }
    if let Ok(fraction) = value.as_float() {
        return Argument::Number(fraction);
    }
    if let Ok(text) = value.clone().into_string() {
        return Argument::Text(text);
    }
    value.as_bool().map_or(Argument::Other, Argument::Boolean)
}
