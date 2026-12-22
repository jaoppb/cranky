//! `sys.audio` for Lua scripts.
use crate::adapters::shared::audio::{AudioOutbox, set_volume, step_volume};
use cranky_events::state::audio::{AudioChange, Mute};
use mlua::{Lua, Value};

/// Adds `sys.audio.set_volume(target, percent)`, `step_volume(target, delta)`,
/// `set_mute(target, muted)` and `toggle_mute(target)`, which queue the request in `outbox` for the
/// module to hand to the hub.
///
/// # Errors
///
/// Returns `mlua::Error` if the `sys` table is missing or a function cannot be set.
pub(super) fn register_sys_audio(lua: &Lua, outbox: &AudioOutbox) -> mlua::Result<()> {
    let table = lua.create_table()?;
    table.set("set_volume", numeric(lua, outbox, set_volume)?)?;
    table.set("step_volume", numeric(lua, outbox, step_volume)?)?;
    let queue = outbox.clone();
    table.set(
        "set_mute",
        lua.create_function(move |_, (target, value): (String, Value)| {
            let Value::Boolean(muted) = value else {
                return Err(wrong_type("a boolean", &value));
            };
            push(&queue, &target, AudioChange::SetMute(Mute::from(muted)))
        })?,
    )?;
    let queue = outbox.clone();
    table.set(
        "toggle_mute",
        lua.create_function(move |_, target: String| {
            push(&queue, &target, AudioChange::ToggleMute)
        })?,
    )?;
    lua.globals().get::<mlua::Table>("sys")?.set("audio", table)
}

/// A function of a target and a number that queues what `change` makes of the number.
fn numeric(
    lua: &Lua,
    outbox: &AudioOutbox,
    change: fn(f64) -> AudioChange,
) -> mlua::Result<mlua::Function> {
    let queue = outbox.clone();
    lua.create_function(move |_, (target, value): (String, Value)| {
        push(&queue, &target, change(number(&value)?))
    })
}

/// The number `value` is; a string is not read as one.
fn number(value: &Value) -> mlua::Result<f64> {
    match value {
        Value::Integer(whole) => Ok(cranky_primitives::numeric::i64_to_f64(*whole)),
        Value::Number(fraction) => Ok(*fraction),
        _ => Err(wrong_type("a number", value)),
    }
}

fn wrong_type(wanted: &str, got: &Value) -> mlua::Error {
    mlua::Error::runtime(format!(
        "sys.audio takes {wanted}, not a {}",
        got.type_name()
    ))
}

fn push(outbox: &AudioOutbox, target: &str, change: AudioChange) -> mlua::Result<()> {
    outbox.push(target, change).map_err(mlua::Error::runtime)
}
