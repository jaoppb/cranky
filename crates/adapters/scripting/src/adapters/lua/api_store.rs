//! `sys.store` for Lua scripts.
use crate::adapters::shared::bound_value::MAX_DEPTH;
use crate::adapters::shared::store::{Flaw, MAX_ITEMS, Refusal, ScriptStore};
use cranky_store::domain::Value as Saved;
use mlua::{IntoLua, Lua, Table, Value};
use std::collections::BTreeMap;

/// Adds `sys.store.get(key)`, `set(key, value)` and `delete(key)`, which read and change the data
/// of the module in `store`.
///
/// # Errors
///
/// Returns `mlua::Error` if the `sys` table is missing or a function cannot be set.
pub(super) fn register_sys_store(lua: &Lua, store: &ScriptStore) -> mlua::Result<()> {
    let table = lua.create_table()?;
    set_get(&table, lua, store.clone())?;
    set_set(&table, lua, store.clone())?;
    set_delete(&table, lua, store.clone())?;
    lua.globals().get::<Table>("sys")?.set("store", table)
}

fn set_get(table: &Table, lua: &Lua, store: ScriptStore) -> mlua::Result<()> {
    let get = lua.create_function(move |lua, key: Value| {
        let saved = store.get(&text_key(&key)?).map_err(raised)?;
        lua_value(lua, &saved)
    })?;
    table.set("get", get)
}

fn set_set(table: &Table, lua: &Lua, store: ScriptStore) -> mlua::Result<()> {
    let set = lua.create_function(move |_, (key, value): (Value, Value)| {
        let key = text_key(&key)?;
        let mut room = MAX_ITEMS;
        let saved = saved_value(&value, (0, &mut room));
        let saved = saved.map_err(|flaw| raised(Refusal::flawed(flaw, &key)))?;
        store.set(&key, saved).map_err(raised)
    })?;
    table.set("set", set)
}

fn set_delete(table: &Table, lua: &Lua, store: ScriptStore) -> mlua::Result<()> {
    let delete =
        lua.create_function(move |_, key: Value| store.delete(&text_key(&key)?).map_err(raised))?;
    table.set("delete", delete)
}

fn raised(refusal: Refusal) -> mlua::Error {
    mlua::Error::external(refusal)
}

/// The key a script gave, which only text is: a number is not turned into one.
fn text_key(key: &Value) -> mlua::Result<String> {
    match key {
        Value::String(text) => text.to_str().ok().map(|text| text.to_string()),
        _ => None,
    }
    .ok_or_else(|| raised(Refusal::Key))
}

/// The saved form of `value`, found `depth` lists and maps down, with `room` items left for the
/// lists and maps still to be read.
fn saved_value(value: &Value, (depth, room): (usize, &mut usize)) -> Result<Saved, Flaw> {
    match value {
        Value::Nil => Ok(Saved::Null),
        Value::Boolean(flag) => Ok(Saved::Bool(*flag)),
        Value::Integer(integer) => Ok(Saved::Integer(*integer)),
        Value::Number(float) => Ok(Saved::Float(*float)),
        Value::String(text) => saved_text(text).map(Saved::Text),
        Value::Table(table) => saved_table(table, (depth, room)),
        _ => Err(Flaw::Unsupported),
    }
}

fn saved_text(text: &mlua::LuaString) -> Result<String, Flaw> {
    let text = text.to_str().map_err(|_| Flaw::NotUtf8)?;
    Ok(text.to_string())
}

/// A table whose keys are all whole numbers from 1 up is a list as long as the largest, its gaps
/// nil; an empty table is one too. Any other table is a map.
fn saved_table(table: &Table, (depth, room): (usize, &mut usize)) -> Result<Saved, Flaw> {
    if depth >= MAX_DEPTH {
        return Err(Flaw::TooDeep);
    }
    let pairs = table.pairs::<Value, Value>().collect::<Result<Vec<_>, _>>();
    let pairs = pairs.map_err(|_| Flaw::Unsupported)?;
    let length = list_length(&pairs);
    let items = length.unwrap_or(pairs.len());
    *room = room.checked_sub(items).ok_or(Flaw::TooLarge)?;
    let next = depth.saturating_add(1);
    match length {
        Some(length) => saved_list(table, length, (next, room)),
        None => saved_map(&pairs, (next, room)),
    }
}

/// The length of the list `pairs` are, `None` when a key is no position of one.
fn list_length(pairs: &[(Value, Value)]) -> Option<usize> {
    pairs
        .iter()
        .try_fold(0, |length: usize, (key, _)| match key {
            Value::Integer(position) if *position > 0 => {
                Some(length.max(usize::try_from(*position).unwrap_or(usize::MAX)))
            }
            _ => None,
        })
}

fn saved_list(
    table: &Table,
    length: usize,
    (depth, room): (usize, &mut usize),
) -> Result<Saved, Flaw> {
    (1..=length)
        .map(|position| {
            let item = table.raw_get(position).map_err(|_| Flaw::Unsupported)?;
            saved_value(&item, (depth, &mut *room))
        })
        .collect::<Result<_, _>>()
        .map(Saved::List)
}

fn saved_map(pairs: &[(Value, Value)], (depth, room): (usize, &mut usize)) -> Result<Saved, Flaw> {
    pairs
        .iter()
        .map(|(key, value)| {
            let Value::String(key) = key else {
                return Err(Flaw::KeyNotText);
            };
            Ok((saved_text(key)?, saved_value(value, (depth, &mut *room))?))
        })
        .collect::<Result<BTreeMap<_, _>, _>>()
        .map(Saved::Map)
}

/// The Lua value a script reads: a new one at every call, with nil at its position in a list.
fn lua_value(lua: &Lua, saved: &Saved) -> mlua::Result<Value> {
    match saved {
        Saved::Null => Ok(Value::Nil),
        Saved::Bool(flag) => Ok(Value::Boolean(*flag)),
        Saved::Integer(integer) => Ok(Value::Integer(*integer)),
        Saved::Float(float) => Ok(Value::Number(*float)),
        Saved::Text(text) => text.as_str().into_lua(lua),
        Saved::List(items) => lua_list(lua, items).map(Value::Table),
        Saved::Map(entries) => lua_map(lua, entries).map(Value::Table),
    }
}

fn lua_list(lua: &Lua, items: &[Saved]) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    for (position, item) in (1_usize..).zip(items) {
        table.raw_set(position, lua_value(lua, item)?)?;
    }
    Ok(table)
}

fn lua_map(lua: &Lua, entries: &BTreeMap<String, Saved>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    for (key, entry) in entries {
        table.raw_set(key.as_str(), lua_value(lua, entry)?)?;
    }
    Ok(table)
}
