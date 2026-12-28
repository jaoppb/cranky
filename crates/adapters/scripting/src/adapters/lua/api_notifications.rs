//! `ui.action.notifications` and `sys.notifications` for Lua scripts.
use super::convert::to_lua;
use crate::adapters::shared::notifications::{Argument, NotificationOutbox, action_request};
use cranky_primitives::numeric::i64_to_f64;
use mlua::{Lua, Value, Variadic};

/// The functions of `sys.notifications`.
const CODE_VERBS: [&str; 6] = [
    "dismiss",
    "clear",
    "set_dnd",
    "toggle_dnd",
    "mark_read",
    "invoke",
];

/// `ui.action.notifications(verb [, id [, key]])`: the click action asking the notification service for
/// `verb`.
///
/// # Errors
///
/// An unknown verb, a `dismiss` or an `invoke` without a valid id, a key that is not a string, or
/// an argument with any other verb.
pub(super) fn notifications_action(
    lua: &Lua,
    (verb, values): (String, Variadic<Value>),
) -> mlua::Result<mlua::Table> {
    let request = action_request(&verb, &arguments(&values)).map_err(mlua::Error::runtime)?;
    let table = lua.create_table()?;
    table.set("Notifications", to_lua(lua, &request)?)?;
    Ok(table)
}

/// Adds `sys.notifications.dismiss(id)`, `clear()`, `set_dnd(on)`, `toggle_dnd()`,
/// `mark_read()` and `invoke(id [, key])`, which queue the request in `outbox` for the module to hand to the hub.
///
/// # Errors
///
/// Returns `mlua::Error` if the `sys` table is missing or a function cannot be set.
pub(super) fn register_sys_notifications(
    lua: &Lua,
    outbox: &NotificationOutbox,
) -> mlua::Result<()> {
    let table = lua.create_table()?;
    for verb in CODE_VERBS {
        let queue = outbox.clone();
        let function = lua.create_function(move |_, values: Variadic<Value>| {
            queue
                .push(verb, &arguments(&values))
                .map_err(mlua::Error::runtime)
        })?;
        table.set(verb, function)?;
    }
    lua.globals()
        .get::<mlua::Table>("sys")?
        .set("notifications", table)
}

fn arguments(values: &[Value]) -> Vec<Argument> {
    values.iter().map(argument).collect()
}

/// What `value` is to the verbs; a string is not read as a number.
pub(super) fn argument(value: &Value) -> Argument {
    match value {
        Value::Nil => Argument::Nothing,
        Value::Integer(whole) => Argument::Number(i64_to_f64(*whole)),
        Value::Number(fraction) => Argument::Number(*fraction),
        Value::Boolean(flag) => Argument::Boolean(*flag),
        Value::String(text) => text
            .to_str()
            .map_or(Argument::Other, |text| Argument::Text(text.to_string())),
        _ => Argument::Other,
    }
}
