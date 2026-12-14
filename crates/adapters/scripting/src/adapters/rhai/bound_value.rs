//! Moves the values bound by `ui.action.call` between Rhai and the action's `ScriptValue`.
use crate::adapters::shared::bound_value::{BindError, check_depth, number};
use cranky_render::vdom::domain::ScriptValue;
use rhai::{Dynamic, ImmutableString};
use std::collections::BTreeMap;

/// The value an action holds for the Rhai `value`, or why there is none.
pub(super) fn to_script_value(value: &Dynamic) -> Result<ScriptValue, BindError> {
    from_dynamic(value, 0)
}

fn from_dynamic(value: &Dynamic, depth: usize) -> Result<ScriptValue, BindError> {
    check_depth(depth)?;
    if let Some(scalar) = scalar_value(value) {
        return scalar;
    }
    let next = depth.saturating_add(1);
    if let Some(items) = value.clone().try_cast::<rhai::Array>() {
        return items
            .iter()
            .map(|item| from_dynamic(item, next))
            .collect::<Result<_, _>>()
            .map(ScriptValue::List);
    }
    if let Some(map) = value.clone().try_cast::<rhai::Map>() {
        return map
            .iter()
            .map(|(key, entry)| Ok((key.to_string(), from_dynamic(entry, next)?)))
            .collect::<Result<BTreeMap<_, _>, BindError>>()
            .map(ScriptValue::Map);
    }
    Err(BindError::Unsupported(if value.is_fnptr() {
        "function"
    } else {
        "value"
    }))
}

/// The bound value of a unit, boolean, number or string, if `value` is one.
fn scalar_value(value: &Dynamic) -> Option<Result<ScriptValue, BindError>> {
    if value.is_unit() {
        return Some(Ok(ScriptValue::Nil));
    }
    if let Ok(flag) = value.as_bool() {
        return Some(Ok(ScriptValue::Bool(flag)));
    }
    if let Ok(integer) = value.as_int() {
        return Some(Ok(ScriptValue::Integer(integer)));
    }
    if let Ok(float) = value.as_float() {
        return Some(number(float));
    }
    let text = value.clone().try_cast::<ImmutableString>()?;
    Some(Ok(ScriptValue::Text(text.to_string())))
}

/// The Rhai value a bound value is when the function receives it; integers stay integers and other numbers are floats.
pub(super) fn to_rhai_value(value: &ScriptValue) -> Dynamic {
    match value {
        ScriptValue::Nil => Dynamic::UNIT,
        ScriptValue::Bool(flag) => Dynamic::from(*flag),
        ScriptValue::Integer(integer) => Dynamic::from_int(*integer),
        ScriptValue::Number(float) => Dynamic::from_float(float.value()),
        ScriptValue::Text(text) => Dynamic::from(text.clone()),
        ScriptValue::List(items) => {
            Dynamic::from(items.iter().map(to_rhai_value).collect::<rhai::Array>())
        }
        ScriptValue::Map(entries) => Dynamic::from(
            entries
                .iter()
                .map(|(key, entry)| (key.as_str().into(), to_rhai_value(entry)))
                .collect::<rhai::Map>(),
        ),
    }
}
