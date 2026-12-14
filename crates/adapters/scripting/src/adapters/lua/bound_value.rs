//! Moves the values bound by `ui.action.call` between Lua and the action's `ScriptValue`.
use crate::adapters::shared::bound_value::{BindError, check_depth, number};
use cranky_render::vdom::domain::ScriptValue;
use mlua::{IntoLua, Lua, Table, Value};
use std::collections::BTreeMap;

/// The value an action holds for the Lua `value`, or why there is none.
pub(super) fn to_script_value(value: &Value) -> Result<ScriptValue, BindError> {
    from_lua(value, 0)
}

fn from_lua(value: &Value, depth: usize) -> Result<ScriptValue, BindError> {
    check_depth(depth)?;
    match value {
        Value::Nil => Ok(ScriptValue::Nil),
        Value::Boolean(flag) => Ok(ScriptValue::Bool(*flag)),
        Value::Integer(integer) => Ok(ScriptValue::Integer(*integer)),
        Value::Number(float) => number(*float),
        Value::String(text) => Ok(ScriptValue::Text(text.to_string_lossy())),
        Value::Table(table) => table_value(table, depth),
        Value::Function(_) => Err(BindError::Unsupported("function")),
        Value::Thread(_) => Err(BindError::Unsupported("thread")),
        _ => Err(BindError::Unsupported("userdata")),
    }
}

/// A table of consecutive integer keys is a list, one of string keys a map; an empty one is a
/// list.
fn table_value(table: &Table, depth: usize) -> Result<ScriptValue, BindError> {
    let pairs: Vec<(Value, Value)> = table
        .pairs::<Value, Value>()
        .filter_map(Result::ok)
        .collect();
    let next = depth.saturating_add(1);
    if pairs.len() == table.raw_len() {
        let mut items = Vec::with_capacity(pairs.len());
        for index in 1..=pairs.len() {
            items.push(from_lua(&table.raw_get(index).unwrap_or(Value::Nil), next)?);
        }
        return Ok(ScriptValue::List(items));
    }
    let mut entries = BTreeMap::new();
    for (key, entry) in &pairs {
        let Value::String(key) = key else {
            return Err(BindError::KeyNotText);
        };
        entries.insert(key.to_string_lossy(), from_lua(entry, next)?);
    }
    Ok(ScriptValue::Map(entries))
}

/// The Lua value a bound value is when the function receives it.
pub(super) fn to_lua_value(lua: &Lua, value: &ScriptValue) -> mlua::Result<Value> {
    match value {
        ScriptValue::Nil => Ok(Value::Nil),
        ScriptValue::Bool(flag) => Ok(Value::Boolean(*flag)),
        ScriptValue::Integer(integer) => Ok(Value::Integer(*integer)),
        ScriptValue::Number(float) => float.value().into_lua(lua),
        ScriptValue::Text(text) => text.as_str().into_lua(lua),
        ScriptValue::List(items) => {
            let table = lua.create_table()?;
            for item in items {
                table.raw_push(to_lua_value(lua, item)?)?;
            }
            Ok(Value::Table(table))
        }
        ScriptValue::Map(entries) => {
            let table = lua.create_table()?;
            for (key, entry) in entries {
                table.raw_set(key.as_str(), to_lua_value(lua, entry)?)?;
            }
            Ok(Value::Table(table))
        }
    }
}
