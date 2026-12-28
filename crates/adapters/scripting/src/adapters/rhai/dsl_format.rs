//! `sys.format` for Rhai scripts.
use crate::adapters::shared::format::{self, FormatError, FormatValue};
use crate::adapters::shared::level::level;
use crate::adapters::shared::script_time::ScriptTime;
use crate::adapters::shared::wording::{NOT_A_FACT, NOT_A_REMARK, ScriptWording};
use rhai::{Dynamic, Engine, EvalAltResult};

/// The `_ns` of the `sys.format` map, which tells its calls from those of any other map.
pub(super) const FORMAT_NAMESPACE: &str = "sys.format";

/// What a registered `sys.format` call returns.
type FormatResult = Result<String, Box<EvalAltResult>>;

/// A rule that writes one value as text.
type OneRule = fn(&FormatValue) -> Result<String, FormatError>;

/// A rule that writes a value as text with one more argument.
type TwoRules = fn(&FormatValue, &FormatValue) -> Result<String, FormatError>;

/// Registers `bytes`, `number`, `pad`, `truncate`, `slug`, `upper` and `time` for the `sys.format` map,
/// which write a value as text by the rules both engines share (`time` writes the time `time`
/// holds), `level`, which picks the item of a list for a value, and `remark`, which follows a fact
/// with its remark when `wording` shows them.
pub(super) fn register_rhai_format(
    engine: &mut Engine,
    time: &ScriptTime,
    wording: &ScriptWording,
) {
    register_one(engine, ("bytes", format::bytes));
    register_one(engine, ("slug", format::slug));
    register_one(engine, ("upper", format::upper));
    register_two(engine, ("number", format::number));
    register_two(engine, ("pad", format::pad));
    register_truncate(engine);
    register_level(engine);
    register_remark(engine, wording);
    register_time(engine, time);
}

/// Registers `time`, with and without the instant it writes.
fn register_time(engine: &mut Engine, time: &ScriptTime) {
    let source = time.clone();
    engine.register_fn(
        "time",
        move |target: rhai::Map, pattern: Dynamic| -> FormatResult {
            check_namespace("time", &target)?;
            format::time(&source, &format_value(&pattern), &FormatValue::Absent)
                .map_err(|error| error.to_string().into())
        },
    );
    let source = time.clone();
    engine.register_fn(
        "time",
        move |target: rhai::Map, pattern: Dynamic, unix: Dynamic| -> FormatResult {
            check_namespace("time", &target)?;
            format::time(&source, &format_value(&pattern), &format_value(&unix))
                .map_err(|error| error.to_string().into())
        },
    );
}

/// Registers `name`, which applies `rule` to its one argument.
fn register_one(engine: &mut Engine, (name, rule): (&'static str, OneRule)) {
    engine.register_fn(
        name,
        move |target: rhai::Map, value: Dynamic| -> FormatResult {
            check_namespace(name, &target)?;
            rule(&format_value(&value)).map_err(|error| error.to_string().into())
        },
    );
}

/// Registers `name`, which applies `rule` to its two arguments.
fn register_two(engine: &mut Engine, (name, rule): (&'static str, TwoRules)) {
    engine.register_fn(
        name,
        move |target: rhai::Map, first: Dynamic, second: Dynamic| -> FormatResult {
            check_namespace(name, &target)?;
            rule(&format_value(&first), &format_value(&second))
                .map_err(|error| error.to_string().into())
        },
    );
}

/// Registers `truncate`, with and without its ellipsis.
fn register_truncate(engine: &mut Engine) {
    engine.register_fn(
        "truncate",
        |target: rhai::Map, text: Dynamic, limit: Dynamic| -> FormatResult {
            check_namespace("truncate", &target)?;
            let (text, limit) = (format_value(&text), format_value(&limit));
            format::truncate(&text, &limit, &FormatValue::Absent)
                .map_err(|error| error.to_string().into())
        },
    );
    engine.register_fn(
        "truncate",
        |target: rhai::Map, text: Dynamic, limit: Dynamic, ellipsis: Dynamic| -> FormatResult {
            check_namespace("truncate", &target)?;
            let (text, limit) = (format_value(&text), format_value(&limit));
            format::truncate(&text, &limit, &format_value(&ellipsis))
                .map_err(|error| error.to_string().into())
        },
    );
}

/// Registers `level`, which returns the item of a list that stands for a value.
fn register_level(engine: &mut Engine) {
    engine.register_fn(
        "level",
        |target: rhai::Map,
         value: Dynamic,
         items: Dynamic|
         -> Result<Dynamic, Box<EvalAltResult>> {
            check_namespace("level", &target)?;
            item_at_level(&format_value(&value), items)
        },
    );
}

/// The item of `items` that stands for `value`; `()` for an empty list.
fn item_at_level(value: &FormatValue, items: Dynamic) -> Result<Dynamic, Box<EvalAltResult>> {
    let list = items.into_array().ok();
    let index = level(value, list.as_ref().map(Vec::len)).map_err(|error| error.to_string())?;
    let item = list
        .zip(index)
        .and_then(|(mut list, index)| (index < list.len()).then(|| list.swap_remove(index)));
    Ok(item.unwrap_or(Dynamic::UNIT))
}

/// Registers `remark`, following `wording`.
fn register_remark(engine: &mut Engine, wording: &ScriptWording) {
    let wording = wording.clone();
    engine.register_fn(
        "remark",
        move |target: rhai::Map, fact: Dynamic, remarks: Dynamic| -> FormatResult {
            check_namespace("remark", &target)?;
            let fact = fact.into_string().map_err(|_| NOT_A_FACT)?;
            let remarks = remark_list(remarks).ok_or(NOT_A_REMARK)?;
            Ok(wording.say(&fact, &remarks))
        },
    );
}

/// The remarks `value` holds: one string, or an array of them.
fn remark_list(value: Dynamic) -> Option<Vec<String>> {
    if value.is_array() {
        let list = value.into_array().ok()?;
        return list
            .into_iter()
            .map(|item| item.into_string().ok())
            .collect();
    }
    value.into_string().ok().map(|one| vec![one])
}

/// Fails unless `target` is the `sys.format` map rather than any other map.
fn check_namespace(function: &str, target: &rhai::Map) -> Result<(), Box<EvalAltResult>> {
    let namespace = target
        .get("_ns")
        .and_then(|value| value.clone().try_cast::<String>());
    if namespace.as_deref() == Some(FORMAT_NAMESPACE) {
        Ok(())
    } else {
        Err(format!("{function} is only defined on sys.format").into())
    }
}

/// `value` as `sys.format` reads it.
fn format_value(value: &Dynamic) -> FormatValue {
    if value.is_unit() {
        FormatValue::Absent
    } else if let Ok(whole) = value.as_int() {
        FormatValue::Whole(whole)
    } else if let Ok(fraction) = value.as_float() {
        FormatValue::Fraction(fraction)
    } else if let Ok(text) = value.clone().into_string() {
        FormatValue::Text(text)
    } else {
        FormatValue::Other
    }
}
