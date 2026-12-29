//! `sys.store` for Rhai scripts, and the `get` and `set` every map has.
//!
//! `get` and `set` are Rhai's own map functions and a registered function answers for every map,
//! so one of each is registered here, which looks at the `_ns` of the map it was called on.
use super::dsl_brightness::queue_brightness;
use super::dsl_sys::monitor_by_id;
use crate::adapters::shared::bound_value::MAX_DEPTH;
use crate::adapters::shared::brightness::BrightnessOutbox;
use crate::adapters::shared::store::{Flaw, Refusal, ScriptStore};
use cranky_store::domain::Value as Saved;
use rhai::{Dynamic, Engine, EvalAltResult, ImmutableString};
use std::collections::BTreeMap;

/// The `_ns` of the `sys.store` map, which tells its calls from those of any other map.
pub(super) const STORE_NAMESPACE: &str = "sys.store";

/// What a registered call returns.
type StoreResult<T> = Result<T, Box<EvalAltResult>>;

/// Registers `get(key)`, `set(key, value)` and `delete(key)` for the `sys.store` map, which read
/// and change the data of the module in `store`.
///
/// Every other map keeps `get` and `set` as they were: `sys.monitors.get` finds a monitor,
/// `sys.brightness.set` queues its request in `brightness`, and the rest read and write keys.
/// Call it after `sys` is registered, as its `get` replaces the one of `sys.monitors`.
pub(super) fn register_rhai_store(
    engine: &mut Engine,
    store: &ScriptStore,
    brightness: &BrightnessOutbox,
) {
    register_get(engine, store.clone());
    register_set(engine, store.clone(), brightness.clone());
    register_delete(engine, store.clone());
}

fn register_get(engine: &mut Engine, store: ScriptStore) {
    engine.register_fn(
        "get",
        move |target: &mut rhai::Map, key: ImmutableString| -> StoreResult<Dynamic> {
            if !is_store(target) {
                return Ok(monitor_by_id(target, &key));
            }
            let saved = store.get(&key).map_err(|refusal| refusal.to_string())?;
            Ok(rhai_value(&saved))
        },
    );
}

fn register_set(engine: &mut Engine, store: ScriptStore, brightness: BrightnessOutbox) {
    engine.register_fn(
        "set",
        move |target: &mut rhai::Map, key: ImmutableString, value: Dynamic| -> StoreResult<()> {
            if is_store(target) {
                return save(&store, &key, &value);
            }
            if !queue_brightness(&brightness, target, (&key, &value)) {
                target.insert(key.as_str().into(), value);
            }
            Ok(())
        },
    );
}

fn register_delete(engine: &mut Engine, store: ScriptStore) {
    engine.register_fn(
        "delete",
        move |target: &mut rhai::Map, key: ImmutableString| -> StoreResult<()> {
            if !is_store(target) {
                return Err("delete is only defined on sys.store".into());
            }
            Ok(store.delete(&key).map_err(|refusal| refusal.to_string())?)
        },
    );
}

fn save(store: &ScriptStore, key: &str, value: &Dynamic) -> StoreResult<()> {
    let saved = saved_value(value, 0).map_err(|flaw| Refusal::flawed(flaw, key).to_string())?;
    Ok(store
        .set(key, saved)
        .map_err(|refusal| refusal.to_string())?)
}

fn is_store(target: &rhai::Map) -> bool {
    target
        .get("_ns")
        .and_then(|value| value.clone().try_cast::<ImmutableString>())
        .is_some_and(|namespace| namespace == STORE_NAMESPACE)
}

/// The saved form of `value`, found `depth` lists and maps down.
fn saved_value(value: &Dynamic, depth: usize) -> Result<Saved, Flaw> {
    let value = value.flatten_clone();
    if let Some(saved) = saved_scalar(&value) {
        return Ok(saved);
    }
    if !value.is_array() && !value.is_map() {
        return Err(Flaw::Unsupported);
    }
    if depth >= MAX_DEPTH {
        return Err(Flaw::TooDeep);
    }
    let next = depth.saturating_add(1);
    match value.try_cast_result::<rhai::Array>() {
        Ok(items) => saved_list(&items, next),
        Err(map) => saved_map(map.cast(), next),
    }
}

/// The saved form of a unit, boolean, number or string, if `value` is one.
fn saved_scalar(value: &Dynamic) -> Option<Saved> {
    if value.is_unit() {
        return Some(Saved::Null);
    }
    if let Ok(flag) = value.as_bool() {
        return Some(Saved::Bool(flag));
    }
    if let Ok(integer) = value.as_int() {
        return Some(Saved::Integer(integer));
    }
    if let Ok(float) = value.as_float() {
        return Some(Saved::Float(float));
    }
    let text = value.clone().try_cast::<ImmutableString>()?;
    Some(Saved::Text(text.to_string()))
}

fn saved_list(items: &[Dynamic], depth: usize) -> Result<Saved, Flaw> {
    items
        .iter()
        .map(|item| saved_value(item, depth))
        .collect::<Result<_, _>>()
        .map(Saved::List)
}

fn saved_map(map: rhai::Map, depth: usize) -> Result<Saved, Flaw> {
    map.into_iter()
        .map(|(key, entry)| Ok((key.to_string(), saved_value(&entry, depth)?)))
        .collect::<Result<BTreeMap<_, _>, _>>()
        .map(Saved::Map)
}

/// The Rhai value a script reads: a new one at every call.
fn rhai_value(saved: &Saved) -> Dynamic {
    match saved {
        Saved::Null => Dynamic::UNIT,
        Saved::Bool(flag) => Dynamic::from(*flag),
        Saved::Integer(integer) => Dynamic::from_int(*integer),
        Saved::Float(float) => Dynamic::from_float(*float),
        Saved::Text(text) => Dynamic::from(text.clone()),
        Saved::List(items) => Dynamic::from(items.iter().map(rhai_value).collect::<rhai::Array>()),
        Saved::Map(entries) => Dynamic::from(
            entries
                .iter()
                .map(|(key, entry)| (key.as_str().into(), rhai_value(entry)))
                .collect::<rhai::Map>(),
        ),
    }
}
