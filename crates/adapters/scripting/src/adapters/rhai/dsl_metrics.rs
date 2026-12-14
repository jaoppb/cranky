//! `sys.metrics.watch_processes` for Rhai scripts.
use crate::adapters::shared::process_watch::ProcessWatchOutbox;
use rhai::Engine;

/// The `_ns` of the `sys.metrics` map, which tells its calls from those of any other map.
pub(super) const METRICS_NAMESPACE: &str = "sys.metrics";

/// Registers `watch_processes(bool)` for the `sys.metrics` map, recording the call in `outbox`.
pub(super) fn register_rhai_metrics(engine: &mut Engine, outbox: &ProcessWatchOutbox) {
    let record = outbox.clone();
    engine.register_fn(
        "watch_processes",
        move |target: rhai::Map, watching: bool| {
            if is_metrics(&target) {
                record.set(watching.into());
            }
        },
    );
}

/// Whether `target` is the `sys.metrics` map rather than any other map.
fn is_metrics(target: &rhai::Map) -> bool {
    target
        .get("_ns")
        .and_then(|value| value.clone().try_cast::<String>())
        .as_deref()
        == Some(METRICS_NAMESPACE)
}
