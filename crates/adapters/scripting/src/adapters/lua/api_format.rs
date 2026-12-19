//! `sys.format` for Lua scripts.
use crate::adapters::shared::format::{self, FormatError, FormatValue};
use crate::adapters::shared::script_time::ScriptTime;
use mlua::Lua;

/// A rule that writes one value as text.
type OneRule = fn(&FormatValue) -> Result<String, FormatError>;

/// A rule that writes a value as text with one more argument.
type TwoRules = fn(&FormatValue, &FormatValue) -> Result<String, FormatError>;

/// Adds `sys.format.bytes`, `number`, `pad`, `truncate`, `slug` and `time`, which write a value
/// as text by the rules both engines share; `time` writes the time `time` holds.
///
/// # Errors
///
/// Returns `mlua::Error` if the `sys` table is missing or a function cannot be set.
pub(super) fn register_sys_format(lua: &Lua, time: &ScriptTime) -> mlua::Result<()> {
    let table = lua.create_table()?;
    set_one(&table, lua, ("bytes", format::bytes))?;
    set_one(&table, lua, ("slug", format::slug))?;
    set_two(&table, lua, ("number", format::number))?;
    set_two(&table, lua, ("pad", format::pad))?;
    set_truncate(&table, lua)?;
    set_time(&table, lua, time)?;
    lua.globals()
        .get::<mlua::Table>("sys")?
        .set("format", table)
}

/// Sets on `table` the function `name`, which applies `rule` to its one argument.
fn set_one(table: &mlua::Table, lua: &Lua, (name, rule): (&str, OneRule)) -> mlua::Result<()> {
    table.set(
        name,
        lua.create_function(move |_, value: mlua::Value| {
            rule(&format_value(&value)).map_err(|error| raised(&error))
        })?,
    )
}

/// Sets on `table` the function `name`, which applies `rule` to its two arguments.
fn set_two(table: &mlua::Table, lua: &Lua, (name, rule): (&str, TwoRules)) -> mlua::Result<()> {
    table.set(
        name,
        lua.create_function(move |_, (first, second): (mlua::Value, mlua::Value)| {
            rule(&format_value(&first), &format_value(&second)).map_err(|error| raised(&error))
        })?,
    )
}

/// Sets `truncate` on `table`.
fn set_truncate(table: &mlua::Table, lua: &Lua) -> mlua::Result<()> {
    table.set(
        "truncate",
        lua.create_function(
            move |_, (text, limit, ellipsis): (mlua::Value, mlua::Value, mlua::Value)| {
                let (text, limit) = (format_value(&text), format_value(&limit));
                format::truncate(&text, &limit, &format_value(&ellipsis))
                    .map_err(|error| raised(&error))
            },
        )?,
    )
}

/// Sets `time` on `table`, writing the time `time` holds.
fn set_time(table: &mlua::Table, lua: &Lua, time: &ScriptTime) -> mlua::Result<()> {
    let source = time.clone();
    table.set(
        "time",
        lua.create_function(move |_, pattern: mlua::Value| {
            format::time(&source, &format_value(&pattern)).map_err(|error| raised(&error))
        })?,
    )
}

/// `value` as `sys.format` reads it.
fn format_value(value: &mlua::Value) -> FormatValue {
    match value {
        mlua::Value::Nil => FormatValue::Absent,
        mlua::Value::Integer(whole) => FormatValue::Whole(*whole),
        mlua::Value::Number(fraction) => FormatValue::Fraction(*fraction),
        mlua::Value::String(text) => FormatValue::Text(text.to_string_lossy()),
        _ => FormatValue::Other,
    }
}

/// The script error of a wrong `sys.format` argument.
fn raised(error: &FormatError) -> mlua::Error {
    mlua::Error::runtime(error.to_string())
}
