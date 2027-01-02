//! `sys.time` for Lua scripts.
use crate::adapters::shared::date::{self, DateArgument, DateError, DateField, YearKind};
use crate::adapters::shared::format::FormatValue;
use crate::adapters::shared::script_time::ScriptTime;
use cranky_time::CalendarDate;
use mlua::Lua;
use std::collections::BTreeMap;

/// The keys of a table that name a date.
const DATE_KEYS: [&str; 3] = ["year", "month", "day"];

/// Adds `sys.time.today`, `date`, `add` and `days_between`, the calendar rules both engines
/// share, reading the time `time` holds.
///
/// # Errors
///
/// Returns `mlua::Error` if the `sys` table is missing or a function cannot be set.
pub(super) fn register_sys_time(lua: &Lua, time: &ScriptTime) -> mlua::Result<()> {
    let table = lua.create_table()?;
    set_today(&table, lua, time)?;
    set_date(&table, lua, time)?;
    set_add(&table, lua)?;
    set_days_between(&table, lua)?;
    lua.globals().get::<mlua::Table>("sys")?.set("time", table)
}

/// Sets `today` on `table`.
fn set_today(table: &mlua::Table, lua: &Lua, time: &ScriptTime) -> mlua::Result<()> {
    let time = time.clone();
    table.set(
        "today",
        lua.create_function(move |lua, ()| date_table(lua, date::today(&time)))?,
    )
}

/// Sets `date` on `table`.
fn set_date(table: &mlua::Table, lua: &Lua, time: &ScriptTime) -> mlua::Result<()> {
    let time = time.clone();
    table.set(
        "date",
        lua.create_function(move |lua, value: mlua::Value| {
            let value = date_argument(&value)?;
            let read = date::date(&time, &value).map_err(|error| raised(&error))?;
            date_table(lua, read)
        })?,
    )
}

/// Sets `add` on `table`.
fn set_add(table: &mlua::Table, lua: &Lua) -> mlua::Result<()> {
    table.set(
        "add",
        lua.create_function(|lua, (start, duration): (mlua::Value, mlua::Value)| {
            let start = date_argument(&start)?;
            let duration = every_key(&duration)?;
            let moved = date::add(&start, &duration).map_err(|error| raised(&error))?;
            date_table(lua, moved)
        })?,
    )
}

/// Sets `days_between` on `table`.
fn set_days_between(table: &mlua::Table, lua: &Lua) -> mlua::Result<()> {
    table.set(
        "days_between",
        lua.create_function(|_, (from, until): (mlua::Value, mlua::Value)| {
            let (from, until) = (date_argument(&from)?, date_argument(&until)?);
            date::days_between(&from, &until).map_err(|error| raised(&error))
        })?,
    )
}

/// The table a script reads `date` from.
fn date_table(lua: &Lua, date: CalendarDate) -> mlua::Result<mlua::Table> {
    let table = lua.create_table()?;
    for (name, field) in date::fields(date) {
        match field {
            DateField::Number(number) => table.set(name, number)?,
            DateField::Flag(leap) => table.set(name, leap == YearKind::Leap)?,
        }
    }
    Ok(table)
}

/// `value` as a date is read: the year, month and day of a table, whatever else it holds.
fn date_argument(value: &mlua::Value) -> mlua::Result<DateArgument> {
    let mlua::Value::Table(table) = value else {
        return Ok(DateArgument::Value(scalar(value)));
    };
    let mut fields = BTreeMap::new();
    for key in DATE_KEYS {
        let held: mlua::Value = table.get(key)?;
        if !held.is_nil() {
            fields.insert(key.to_string(), scalar(&held));
        }
    }
    Ok(DateArgument::Fields(fields))
}

/// `value` as a duration is read: every key of a table, so that an unknown one is refused.
fn every_key(value: &mlua::Value) -> mlua::Result<DateArgument> {
    let mlua::Value::Table(table) = value else {
        return Ok(DateArgument::Value(scalar(value)));
    };
    let mut fields = BTreeMap::new();
    for pair in table.pairs::<mlua::Value, mlua::Value>() {
        let (key, held) = pair?;
        // A key that is no string is no key of a duration, as the empty one is not.
        let key = key
            .as_string()
            .map_or_else(String::new, mlua::LuaString::to_string_lossy);
        fields.insert(key, scalar(&held));
    }
    Ok(DateArgument::Fields(fields))
}

fn scalar(value: &mlua::Value) -> FormatValue {
    match value {
        mlua::Value::Nil => FormatValue::Absent,
        mlua::Value::Integer(whole) => FormatValue::Whole(*whole),
        mlua::Value::Number(fraction) => FormatValue::Fraction(*fraction),
        mlua::Value::String(text) => FormatValue::Text(text.to_string_lossy()),
        _ => FormatValue::Other,
    }
}

/// The script error of a `sys.time` call with no answer.
fn raised(error: &DateError) -> mlua::Error {
    mlua::Error::runtime(error.to_string())
}
