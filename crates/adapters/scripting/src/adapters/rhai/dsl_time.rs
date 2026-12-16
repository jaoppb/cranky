//! `sys.time.format` for Rhai scripts.
use crate::adapters::shared::script_time::ScriptTime;
use rhai::{Engine, EvalAltResult};

/// The `_ns` of the `sys.time` map, which tells its calls from those of any other map.
pub(super) const TIME_NAMESPACE: &str = "sys.time";

/// Registers `format(pattern)` for the `sys.time` map, writing the time `time` holds.
pub(super) fn register_rhai_time(engine: &mut Engine, time: &ScriptTime) {
    let source = time.clone();
    engine.register_fn(
        "format",
        move |target: rhai::Map, pattern: &str| -> Result<String, Box<EvalAltResult>> {
            if is_time(&target) {
                Ok(source.format(pattern))
            } else {
                Err("format is only defined on sys.time".into())
            }
        },
    );
}

/// Whether `target` is the `sys.time` map rather than any other map.
fn is_time(target: &rhai::Map) -> bool {
    target
        .get("_ns")
        .and_then(|value| value.clone().try_cast::<String>())
        .as_deref()
        == Some(TIME_NAMESPACE)
}
