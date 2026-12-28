//! `sys.format` for Lua scripts.
use crate::adapters::shared::format::{self, FormatError, FormatValue};
use crate::adapters::shared::level::level;
use crate::adapters::shared::script_time::ScriptTime;
use crate::adapters::shared::wording::{NOT_A_FACT, NOT_A_REMARK, ScriptWording};
use mlua::Lua;

/// A rule that writes one value as text.
type OneRule = fn(&FormatValue) -> Result<String, FormatError>;

/// A rule that writes a value as text with one more argument.
type TwoRules = fn(&FormatValue, &FormatValue) -> Result<String, FormatError>;

/// Adds `sys.format.bytes`, `number`, `pad`, `truncate`, `slug`, `upper` and `time`, which write a value
/// as text by the rules both engines share (`time` writes the time `time` holds), and `level`,
/// which picks the item of a list for a value, and `remark`, which follows a fact with its remark
/// when `wording` shows them.
///
/// # Errors
///
/// Returns `mlua::Error` if the `sys` table is missing or a function cannot be set.
pub(super) fn register_sys_format(
    lua: &Lua,
    time: &ScriptTime,
    wording: &ScriptWording,
) -> mlua::Result<()> {
    let table = lua.create_table()?;
    set_one(&table, lua, ("bytes", format::bytes))?;
    set_one(&table, lua, ("slug", format::slug))?;
    set_one(&table, lua, ("upper", format::upper))?;
    set_two(&table, lua, ("number", format::number))?;
    set_two(&table, lua, ("pad", format::pad))?;
    set_truncate(&table, lua)?;
    set_level(&table, lua)?;
    set_time(&table, lua, time)?;
    set_remark(&table, lua, wording)?;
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

/// Sets `level` on `table`, which returns the item of a list that stands for a value.
fn set_level(table: &mlua::Table, lua: &Lua) -> mlua::Result<()> {
    table.set(
        "level",
        lua.create_function(|_, (value, items): (mlua::Value, mlua::Value)| {
            item_at_level(&format_value(&value), &items)
        })?,
    )
}

/// The item of `items` that stands for `value`; `nil` for an empty list.
fn item_at_level(value: &FormatValue, items: &mlua::Value) -> mlua::Result<mlua::Value> {
    let list = items.as_table();
    let index = level(value, list.map(mlua::Table::raw_len)).map_err(|error| raised(&error))?;
    match (list, index) {
        (Some(list), Some(index)) => list.raw_get(index.saturating_add(1)),
        _ => Ok(mlua::Value::Nil),
    }
}

/// Sets `time` on `table`, writing the time `time` holds.
fn set_time(table: &mlua::Table, lua: &Lua, time: &ScriptTime) -> mlua::Result<()> {
    let source = time.clone();
    table.set(
        "time",
        lua.create_function(move |_, (pattern, unix): (mlua::Value, mlua::Value)| {
            format::time(&source, &format_value(&pattern), &format_value(&unix))
                .map_err(|error| raised(&error))
        })?,
    )
}

/// Sets `remark` on `table`, following `wording`.
fn set_remark(table: &mlua::Table, lua: &Lua, wording: &ScriptWording) -> mlua::Result<()> {
    let wording = wording.clone();
    table.set(
        "remark",
        lua.create_function(move |_, (fact, remarks): (mlua::Value, mlua::Value)| {
            let fact = text(&fact).ok_or_else(|| mlua::Error::runtime(NOT_A_FACT))?;
            let remarks =
                remark_list(&remarks).ok_or_else(|| mlua::Error::runtime(NOT_A_REMARK))?;
            Ok(wording.say(&fact, &remarks))
        })?,
    )
}

/// `value` when it is a string.
fn text(value: &mlua::Value) -> Option<String> {
    value.as_string().map(mlua::LuaString::to_string_lossy)
}

/// The remarks `value` holds: one string, or a list of them.
fn remark_list(value: &mlua::Value) -> Option<Vec<String>> {
    match value {
        mlua::Value::Table(list) => list
            .sequence_values::<mlua::Value>()
            .map(|item| item.ok().as_ref().and_then(text))
            .collect(),
        one => text(one).map(|one| vec![one]),
    }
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
