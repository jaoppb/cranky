//! `sys.brightness.set` and `sys.brightness.step` for Rhai scripts.
use crate::adapters::shared::brightness::BrightnessOutbox;
use cranky_primitives::numeric::i64_to_f64;
use rhai::Engine;

/// The `_ns` of the `sys.brightness` map, which tells its calls from those of any other map.
pub(super) const BRIGHTNESS_NAMESPACE: &str = "sys.brightness";

/// What a verb does with the monitor and the number a script gave it.
type Queue = fn(&BrightnessOutbox, String, f64);

/// Registers `set(monitor, percent)` and `step(monitor, delta)` for the `sys.brightness` map,
/// each taking a whole or a fractional number and queuing the request in `outbox`.
pub(super) fn register_rhai_brightness(engine: &mut Engine, outbox: &BrightnessOutbox) {
    register_verb(engine, outbox, ("set", BrightnessOutbox::set));
    register_verb(engine, outbox, ("step", BrightnessOutbox::step));
}

/// Registers the verb `name`, which runs `queue` on `outbox` for a whole or a fractional number.
fn register_verb(engine: &mut Engine, outbox: &BrightnessOutbox, (name, queue): (&str, Queue)) {
    let fractional = outbox.clone();
    engine.register_fn(
        name,
        move |target: rhai::Map, monitor: String, amount: f64| {
            if is_brightness(&target) {
                queue(&fractional, monitor, amount);
            }
        },
    );
    let whole = outbox.clone();
    engine.register_fn(
        name,
        move |target: rhai::Map, monitor: String, amount: i64| {
            if is_brightness(&target) {
                queue(&whole, monitor, i64_to_f64(amount));
            }
        },
    );
}

/// Whether `target` is the `sys.brightness` map rather than any other map.
fn is_brightness(target: &rhai::Map) -> bool {
    target
        .get("_ns")
        .and_then(|value| value.clone().try_cast::<String>())
        .as_deref()
        == Some(BRIGHTNESS_NAMESPACE)
}
