//! `sys.brightness.set` and `sys.brightness.step` for Rhai scripts.
use crate::adapters::shared::brightness::BrightnessOutbox;
use cranky_primitives::numeric::i64_to_f64;
use rhai::{Dynamic, Engine};

/// The `_ns` of the `sys.brightness` map, which tells its calls from those of any other map.
pub(super) const BRIGHTNESS_NAMESPACE: &str = "sys.brightness";

/// What a verb does with the monitor and the number a script gave it.
type Queue = fn(&BrightnessOutbox, String, f64);

/// Registers `step(monitor, delta)` for the `sys.brightness` map, taking a whole or a fractional
/// number and queuing the request in `outbox`. Its `set` shares its name with every map's and is
/// answered by [`queue_brightness`].
pub(super) fn register_rhai_brightness(engine: &mut Engine, outbox: &BrightnessOutbox) {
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

/// Queues `sys.brightness.set(monitor, percent)` in `outbox` when `target` is that map and
/// `percent` a number, and says whether it did.
pub(super) fn queue_brightness(
    outbox: &BrightnessOutbox,
    target: &rhai::Map,
    (monitor, percent): (&str, &Dynamic),
) -> bool {
    let whole = percent.as_int().ok().map(i64_to_f64);
    let Some(percent) = percent.as_float().ok().or(whole) else {
        return false;
    };
    let ours = is_brightness(target);
    if ours {
        outbox.set(monitor.to_string(), percent);
    }
    ours
}

/// Whether `target` is the `sys.brightness` map rather than any other map.
fn is_brightness(target: &rhai::Map) -> bool {
    target
        .get("_ns")
        .and_then(|value| value.clone().try_cast::<String>())
        .as_deref()
        == Some(BRIGHTNESS_NAMESPACE)
}
