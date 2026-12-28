//! `ui.action.systray_menu` and `sys.systray` for Lua scripts.
use super::api_notifications::argument;
use super::convert::to_lua;
use crate::adapters::shared::systray_menu::{MenuOutbox, menu_request};
use mlua::{Lua, Value, Variadic};

/// `ui.action.systray_menu(verb [, id])`: the click action asking the open tray menu for `verb`.
///
/// # Errors
///
/// An unknown verb, an `activate` or `open` without a whole number, or an argument to `close`.
pub(super) fn systray_menu_action(
    lua: &Lua,
    (verb, values): (String, Variadic<Value>),
) -> mlua::Result<mlua::Table> {
    let arguments: Vec<_> = values.iter().map(argument).collect();
    let request = menu_request(&verb, &arguments).map_err(mlua::Error::runtime)?;
    let table = lua.create_table()?;
    table.set("SystrayMenu", to_lua(lua, &request)?)?;
    Ok(table)
}

/// Adds `sys.systray.close_menu()`, which queues the request in `outbox`.
///
/// # Errors
///
/// Returns `mlua::Error` if the `sys` table is missing or a function cannot be set.
pub(super) fn register_sys_systray(lua: &Lua, outbox: &MenuOutbox) -> mlua::Result<()> {
    let queue = outbox.clone();
    let close = lua.create_function(move |_, ()| {
        queue.close();
        Ok(())
    })?;
    let table = lua.create_table()?;
    table.set("close_menu", close)?;
    lua.globals()
        .get::<mlua::Table>("sys")?
        .set("systray", table)
}
