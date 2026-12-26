//! System metrics, as the default configuration with each case's changes reads them.

use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::metrics::MetricsState;
use serde_json::{Value, json};

const GIB: u64 = 1 << 30;

/// Sets the fields of `patch` in `target`, objects key by key.
fn overwrite(target: &mut Value, patch: &Value) {
    match (target, patch) {
        (Value::Object(target), Value::Object(patch)) => {
            for (key, value) in patch {
                overwrite(target.entry(key).or_insert(Value::Null), value);
            }
        }
        (target, patch) => target.clone_from(patch),
    }
}

/// Publishes the usual readings with each of `patches` over them, under the hub's configuration.
fn publish(hub: &SignalHub, patches: &[Value]) -> Vec<SignalKind> {
    let config = hub.config_rx().borrow().metrics().clone();
    let base = MetricsState::default().with_config(config);
    let Ok(mut state) = serde_json::to_value(base) else {
        return Vec::new();
    };
    for patch in std::iter::once(&usual()).chain(patches) {
        overwrite(&mut state, patch);
    }
    let Ok(state) = serde_json::from_value(state) else {
        return Vec::new();
    };
    hub.metrics_tx().send_replace(state);
    vec![SignalKind::Metrics]
}

fn disk(mount: &str, (used, total): (u64, u64)) -> Value {
    json!({
        "name": "disk", "mount_point": mount, "total_bytes": total,
        "available_bytes": total.saturating_sub(used), "used_bytes": used,
    })
}

/// CPU 42 %, RAM 38 %, swap 5 % and disk 47 %.
fn usual() -> Value {
    json!({
        "cpu_usage": 42.0,
        "per_core": [61.0, 24.0, 55.0, 12.0, 83.0, 37.0, 48.0, 16.0],
        "memory_used": 6_100 * GIB / 1_000, "memory_total": 16 * GIB,
        "swap_used": GIB / 5, "swap_total": 4 * GIB,
        "disks": [disk("/", (235 * GIB, 500 * GIB))],
    })
}

/// Five processes with names `prefix` followed by their rank.
fn processes(prefix: &str) -> Value {
    let list: Vec<Value> = (1_u32..=5)
        .map(|rank| {
            let cpu = 40_u32.saturating_sub(rank.saturating_mul(6));
            let memory = u64::from(rank).saturating_mul(GIB / 3);
            json!({"pid": rank.saturating_mul(1_111), "name": format!("{prefix}{rank}"),
                   "cpu": cpu, "memory_bytes": memory})
        })
        .collect();
    let by_memory: Vec<&Value> = list.iter().rev().collect();
    json!({"processes": {"by_cpu": list, "by_memory": by_memory}})
}

fn interface(name: &str, (rx, tx): (u64, u64)) -> Value {
    json!({"name": name, "rx": rx, "tx": tx})
}

fn sensor(label: &str, degrees: f64) -> Value {
    json!({"label": label, "temperature": degrees})
}

/// What the popup shows besides the bar's readings: disks, processes, interfaces and sensors.
fn details() -> [Value; 3] {
    [
        json!({"disks": [disk("/", (235 * GIB, 500 * GIB)),
                         disk("/home", (610 * GIB, 900 * GIB))]}),
        processes("worker-"),
        json!({
            "interfaces": [interface("eth0", (3_400_000, 1_200_000)),
                           interface("wlan0", (52_000, 8_000))],
            "sensors": [sensor("CPU package", 55.0), sensor("GPU edge", 48.0),
                        sensor("NVMe", 41.0)],
        }),
    ]
}

fn celsius() -> Value {
    json!({"config": {"temperature": "celsius"}, "temperature": 55.0})
}

/// The bar's readings alone.
pub(crate) fn usual_readings(hub: &SignalHub) -> Vec<SignalKind> {
    publish(hub, &[])
}

/// CPU 65 % (`warning`), RAM 91 % (`critical`) and no swap.
fn level_readings() -> Value {
    json!({"cpu_usage": 65.0, "memory_used": 14_560 * GIB / 1_000,
           "swap_used": 0, "swap_total": 0})
}

pub(crate) fn levels(hub: &SignalHub) -> Vec<SignalKind> {
    publish(hub, &[level_readings()])
}

fn absolute_readings() -> Value {
    json!({
        "config": {"memory": "absolute", "swap": "absolute", "disk": "absolute",
                   "network": "tx_rx", "temperature": "celsius"},
        "network_rx": 3_400_000, "network_tx": 1_200_000, "temperature": 55.0,
    })
}

/// Memory, swap and disk absolute, network and temperature on.
pub(crate) fn text_readings(hub: &SignalHub) -> Vec<SignalKind> {
    publish(hub, &[absolute_readings()])
}

/// The widest value of every text reading.
fn widest() -> Value {
    let most = 1_023 * GIB + 900 * (GIB / 1_024);
    json!({
        "cpu_usage": 100.0, "memory_used": most, "memory_total": most,
        "swap_used": most, "swap_total": most, "disks": [disk("/", (most, most))],
        "network_rx": 1_072_600_000, "network_tx": 1_072_600_000,
    })
}

/// The widest text readings, with no temperature sensor.
pub(crate) fn widest_without_sensor(hub: &SignalHub) -> Vec<SignalKind> {
    let no_sensor = json!({"temperature": null});
    publish(hub, &[absolute_readings(), widest(), no_sensor])
}

/// CPU 42 % and a temperature of `degrees` Celsius alone.
fn cpu_and_temperature(degrees: f64) -> Value {
    json!({
        "config": {"memory": "disabled", "swap": "disabled", "disk": "disabled",
                   "temperature": "celsius"},
        "temperature": degrees,
    })
}

/// A temperature at the `warning` level.
pub(crate) fn temperature_warning(hub: &SignalHub) -> Vec<SignalKind> {
    publish(hub, &[cpu_and_temperature(74.0)])
}

/// A temperature at the `critical` level.
pub(crate) fn temperature_critical(hub: &SignalHub) -> Vec<SignalKind> {
    publish(hub, &[cpu_and_temperature(88.0)])
}

/// Every metric disabled.
pub(crate) fn all_disabled(hub: &SignalHub) -> Vec<SignalKind> {
    let off = json!({"config": {"cpu": "disabled", "memory": "disabled", "swap": "disabled",
                                "disk": "disabled", "network": "disabled",
                                "temperature": "disabled"}});
    publish(hub, &[off])
}

/// The card's default rows, temperature among them.
pub(crate) fn card(hub: &SignalHub) -> Vec<SignalKind> {
    publish(hub, &[celsius()])
}

/// The disk tile alone, in the card.
pub(crate) fn card_disk(hub: &SignalHub) -> Vec<SignalKind> {
    let disk = json!({"config": {"cpu": "disabled", "memory": "disabled", "swap": "disabled"}});
    publish(hub, &[disk])
}

pub(crate) fn card_levels(hub: &SignalHub) -> Vec<SignalKind> {
    publish(hub, &[celsius(), level_readings()])
}

/// The widest absolute values, in Fahrenheit.
pub(crate) fn card_widest(hub: &SignalHub) -> Vec<SignalKind> {
    let fahrenheit = json!({"config": {"temperature": "fahrenheit"}, "temperature": 212.0});
    publish(hub, &[absolute_readings(), widest(), fahrenheit])
}

/// The popup with 8 cores, swap, 2 disks, 5 processes, 2 interfaces and 3 sensors.
pub(crate) fn popup(hub: &SignalHub) -> Vec<SignalKind> {
    let [disks, processes, rest] = details();
    publish(hub, &[celsius(), disks, processes, rest])
}

/// Long mount paths, process, interface and sensor names.
pub(crate) fn popup_long_text(hub: &SignalHub) -> Vec<SignalKind> {
    let long = json!({
        "disks": [disk("/mnt/archive/photographs/2026/unsorted-imports", (610 * GIB, 900 * GIB))],
        "interfaces": [interface("enp0s31f6-docking-station-ethernet-adapter", (52_000, 8_000))],
        "sensors": [sensor("Composite temperature of the second solid state drive", 41.0)],
    });
    let processes = processes("a-background-indexing-service-with-a-very-long-name-");
    publish(hub, &[celsius(), long, processes])
}

/// 32 cores.
pub(crate) fn popup_many_cores(hub: &SignalHub) -> Vec<SignalKind> {
    let [disks, processes, rest] = details();
    let cores: Vec<u32> = (0_u32..32)
        .map(|core| core.saturating_mul(37) % 101)
        .collect();
    publish(
        hub,
        &[
            celsius(),
            disks,
            processes,
            rest,
            json!({"per_core": cores}),
        ],
    )
}

/// A process on every core of 32, past 100 % CPU.
pub(crate) fn popup_busy_process(hub: &SignalHub) -> Vec<SignalKind> {
    let [disks, _, rest] = details();
    let busy = json!({"pid": 4_194_304, "name": "compiler", "cpu": 3200.0, "memory_bytes": GIB});
    let processes = json!({"processes": {"by_cpu": [busy], "by_memory": []}});
    publish(hub, &[celsius(), disks, processes, rest])
}

/// No process list yet.
pub(crate) fn popup_sampling(hub: &SignalHub) -> Vec<SignalKind> {
    let [disks, _, rest] = details();
    publish(hub, &[celsius(), disks, rest])
}

/// CPU disabled; no swap, disk, interface or sensor.
pub(crate) fn popup_minimal(hub: &SignalHub) -> Vec<SignalKind> {
    let minimal = json!({"config": {"cpu": "disabled"}, "swap_used": 0, "swap_total": 0,
                         "disks": []});
    publish(hub, &[minimal, processes("worker-")])
}

/// Sensors at `warning` and `critical` in Fahrenheit, bars at both levels.
pub(crate) fn popup_hot(hub: &SignalHub) -> Vec<SignalKind> {
    let [disks, processes, _] = details();
    let hot = json!({
        "config": {"temperature": "fahrenheit"},
        "sensors": [sensor("CPU package", 170.0), sensor("GPU edge", 190.0),
                    sensor("NVMe", 110.0)],
    });
    publish(hub, &[disks, processes, level_readings(), hot])
}
