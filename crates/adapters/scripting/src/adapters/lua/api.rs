//! The globals a Lua module script sees: `ui`, `signals`, `config` and `sys`, and the `cranky`
//! table holding them.
use super::api_elements::{bar_command, create_ui_action_table, create_ui_element_table};
use super::convert::LuaMonitor;
use crate::adapters::shared::bar_command::BarOutbox;
use crate::adapters::shared::brightness::BrightnessOutbox;
use crate::adapters::shared::mpris::{MprisOutbox, VALUE_VERBS};
use crate::adapters::shared::process_watch::ProcessWatchOutbox;
use crate::adapters::shared::script_time::ScriptTime;
use crate::adapters::shared::sys::{env_var, hostname, run_shell_command};
use cranky_events::state::mpris::MprisNumber;
use cranky_primitives::ScriptMonitorInfo;
use mlua::Lua;

/// Registers the `cranky`, `ui`, `signals`, `config`, and `sys` APIs in Lua globals.
///
/// # Errors
///
/// Returns `mlua::Error` if table creation or function registration fails.
pub(crate) fn register_cranky_api(lua: &Lua) -> mlua::Result<()> {
    let ui_table = lua.create_table()?;
    let element_table = create_ui_element_table(lua)?;
    let action_table = create_ui_action_table(lua)?;

    ui_table.set("element", element_table.clone())?;
    ui_table.set("action", action_table)?;
    for (key, value) in element_table.pairs::<String, mlua::Function>().flatten() {
        ui_table.set(key, value)?;
    }

    let signals_table = lua.create_table()?;
    let config_table = lua.create_table()?;
    let sys_table = create_sys_table(lua)?;

    let cranky_table = lua.create_table()?;
    cranky_table.set("ui", ui_table.clone())?;
    cranky_table.set("signals", signals_table.clone())?;
    cranky_table.set("config", config_table.clone())?;
    cranky_table.set("sys", sys_table.clone())?;

    let globals = lua.globals();
    globals.set("cranky", cranky_table)?;
    globals.set("ui", ui_table)?;
    globals.set("signals", signals_table)?;
    globals.set("config", config_table)?;
    globals.set("sys", sys_table)?;

    Ok(())
}

/// Legacy alias for `register_cranky_api`.
///
/// # Errors
///
/// Returns `mlua::Error` if table creation or function registration fails.
pub(crate) fn register_vdom_dsl(lua: &Lua) -> mlua::Result<()> {
    register_cranky_api(lua)
}

macro_rules! register_lua_log_methods {
    ($lua:expr, $table:expr, $(($name:literal, $level:ident)),*) => {
        $(
            $table.set(
                $name,
                $lua.create_function(|_, msg: String| {
                    tracing::$level!("{msg}");
                    Ok(())
                })?,
            )?;
        )*
    };
}

fn create_sys_log_table(lua: &Lua) -> mlua::Result<mlua::Table> {
    let log_table = lua.create_table()?;
    register_lua_log_methods!(
        lua,
        log_table,
        ("debug", debug),
        ("info", info),
        ("warn", warn),
        ("error", error)
    );
    Ok(log_table)
}

fn create_sys_monitors_table(lua: &Lua) -> mlua::Result<mlua::Table> {
    let monitors_table = lua.create_table()?;
    monitors_table.set("all", lua.create_function(all_monitors)?)?;
    monitors_table.set("focused", lua.create_function(focused_monitor)?)?;
    monitors_table.set("current", lua.create_function(focused_monitor)?)?;
    monitors_table.set(
        "get",
        lua.create_function(|lua, id: String| {
            find_monitor(lua, |monitor| monitor.id().as_str() == id)
        })?,
    )?;
    monitors_table.set(
        "by_name",
        lua.create_function(|lua, name: String| {
            find_monitor(lua, |monitor| monitor.display_name() == name)
        })?,
    )?;
    Ok(monitors_table)
}

/// `sys.monitors.all()`: the monitors the last refresh listed, or an empty table before it.
fn all_monitors(lua: &Lua, (): ()) -> mlua::Result<mlua::Table> {
    let globals = lua.globals();
    let raw_monitors = globals.get::<Option<mlua::Table>>("_raw_monitors")?;
    if let Some(monitors) = raw_monitors {
        return Ok(monitors);
    }
    lua.create_table()
}

/// `sys.monitors.focused()` and `sys.monitors.current()`: the monitor the last refresh found
/// focused, if any.
fn focused_monitor(lua: &Lua, (): ()) -> mlua::Result<Option<mlua::Value>> {
    let globals = lua.globals();
    let raw_focused = globals.get::<Option<mlua::Value>>("_raw_focused_monitor")?;
    Ok(raw_focused)
}

/// `sys.monitors.get(id)` and `sys.monitors.by_name(name)`: the first monitor the last refresh
/// listed that `matches`, if any.
fn find_monitor(
    lua: &Lua,
    matches: impl Fn(&ScriptMonitorInfo) -> bool,
) -> mlua::Result<Option<mlua::Value>> {
    let globals = lua.globals();
    let raw_monitors = globals.get::<Option<mlua::Table>>("_raw_monitors")?;
    let Some(monitors) = raw_monitors else {
        return Ok(None);
    };
    for pair in monitors.sequence_values::<mlua::Value>() {
        if let Ok(mlua::Value::UserData(user_data)) = pair
            && let Ok(monitor) = user_data.borrow::<LuaMonitor>()
            && matches(&monitor.0)
        {
            return Ok(Some(mlua::Value::UserData(user_data)));
        }
    }
    Ok(None)
}

fn create_sys_table(lua: &Lua) -> mlua::Result<mlua::Table> {
    let sys = lua.create_table()?;
    sys.set(
        "exec",
        lua.create_function(|_, cmd: String| {
            run_shell_command(&cmd);
            Ok(())
        })?,
    )?;
    sys.set(
        "env",
        lua.create_function(|_, name: String| Ok(env_var(&name)))?,
    )?;
    sys.set("hostname", lua.create_function(|_, ()| Ok(hostname()))?)?;

    let log_table = create_sys_log_table(lua)?;
    sys.set("log", log_table)?;

    let monitors_table = create_sys_monitors_table(lua)?;
    sys.set("monitors", monitors_table)?;

    Ok(sys)
}

/// Adds `sys.bar(verb, name [, opts])`, which queues the command in `outbox` for the module to
/// hand to the app, acting on the focused monitor unless `opts.monitor` names others.
///
/// # Errors
///
/// Returns `mlua::Error` if the `sys` table is missing or the function cannot be set.
pub(super) fn register_sys_bar(lua: &Lua, outbox: &BarOutbox) -> mlua::Result<()> {
    let outbox = outbox.clone();
    let queue = lua.create_function(
        move |_, (verb, name, opts): (String, String, Option<mlua::Table>)| {
            outbox.push(bar_command(&verb, name, opts.as_ref())?);
            Ok(())
        },
    )?;
    lua.globals().get::<mlua::Table>("sys")?.set("bar", queue)
}

/// Adds `sys.brightness.set(monitor, percent)` and `sys.brightness.step(monitor, delta)`, which
/// queue the request in `outbox` for the module to hand to the hub.
///
/// # Errors
///
/// Returns `mlua::Error` if the `sys` table is missing or a function cannot be set.
pub(super) fn register_sys_brightness(lua: &Lua, outbox: &BrightnessOutbox) -> mlua::Result<()> {
    let table = lua.create_table()?;
    let queue = outbox.clone();
    table.set(
        "set",
        lua.create_function(move |_, (monitor, percent): (String, f64)| {
            queue.set(monitor, percent);
            Ok(())
        })?,
    )?;
    let queue = outbox.clone();
    table.set(
        "step",
        lua.create_function(move |_, (monitor, delta): (String, f64)| {
            queue.step(monitor, delta);
            Ok(())
        })?,
    )?;
    lua.globals()
        .get::<mlua::Table>("sys")?
        .set("brightness", table)
}

/// Adds `sys.mpris.seek`, `set_position`, `set_volume` and `step_volume`, each taking the player
/// and a number, and `sys.mpris.watch_position(bool)`, which queue the control and record the
/// request in `outbox` for the module to hand on.
///
/// # Errors
///
/// Returns `mlua::Error` if the `sys` table is missing or a function cannot be set.
pub(super) fn register_sys_mpris(lua: &Lua, outbox: &MprisOutbox) -> mlua::Result<()> {
    let table = lua.create_table()?;
    for (name, command) in VALUE_VERBS {
        let queue = outbox.clone();
        let function = lua.create_function(move |_, (player, value): (String, f64)| {
            queue.push(player, command(MprisNumber::new(value)));
            Ok(())
        })?;
        table.set(name, function)?;
    }
    let record = outbox.clone();
    table.set(
        "watch_position",
        lua.create_function(move |_, watching: bool| {
            record.watch(watching.into());
            Ok(())
        })?,
    )?;
    lua.globals().get::<mlua::Table>("sys")?.set("mpris", table)
}

/// Adds `sys.metrics.watch_processes(bool)`, which records in `outbox` whether the script wants
/// the top processes sampled, for the module to hand to the hub.
///
/// # Errors
///
/// Returns `mlua::Error` if the `sys` table is missing or the function cannot be set.
pub(super) fn register_sys_metrics(lua: &Lua, outbox: &ProcessWatchOutbox) -> mlua::Result<()> {
    let table = lua.create_table()?;
    let record = outbox.clone();
    table.set(
        "watch_processes",
        lua.create_function(move |_, watching: bool| {
            record.set(watching.into());
            Ok(())
        })?,
    )?;
    lua.globals()
        .get::<mlua::Table>("sys")?
        .set("metrics", table)
}

/// Adds `sys.time.format(pattern)`, which writes the time of the latest `time` signal (the
/// system's time before the first one) as `pattern` says, like C's `strftime`.
///
/// # Errors
///
/// Returns `mlua::Error` if the `sys` table is missing or the function cannot be set.
pub(super) fn register_sys_time(lua: &Lua, time: &ScriptTime) -> mlua::Result<()> {
    let table = lua.create_table()?;
    let source = time.clone();
    table.set(
        "format",
        lua.create_function(move |_, pattern: String| Ok(source.format(&pattern)))?,
    )?;
    lua.globals().get::<mlua::Table>("sys")?.set("time", table)
}
