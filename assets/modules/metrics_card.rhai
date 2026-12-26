import "options" as options;
import "parts" as parts;

let state = ();

// The `temperature_max` option, unset until a number above 0 is given.
let custom_max = ();

fn init() {
    let options = if "options" in config { config.options } else if "module" in config { config["module"] } else { config };
    if !("temperature_max" in options) { return; }
    let value = options["temperature_max"];
    let kind = type_of(value);
    if (kind == "i64" || kind == "f64") && value > 0 {
        custom_max = value;
    } else {
        sys.log.warn(options::rejected("metrics_card", "temperature_max", value, "a number above 0", "the default"));
    }
}

fn metadata() {
    #{
        subscriptions: ["metrics"],
        styles: ["card", "parts", "metrics_card"]
    }
}

fn refresh() {
    state = if "metrics" in signals { signals.metrics } else { () };
}

fn is_enabled(cfg, metric_name, mode) {
    let options = if "options" in cfg { cfg.options } else if "module" in cfg { cfg["module"] } else { cfg };
    if metric_name in options && options[metric_name] == false { return false; }
    mode != () && mode != "disabled"
}

// The value under `key`, or `()` when the map has none.
fn field(map, key) {
    if key in map { map[key] } else { () }
}

fn percent_of(used, total) {
    if total <= 0.0 { return 0.0; }
    let percent = used.to_float() / total.to_float() * 100.0;
    if percent > 100.0 { return 100.0; }
    if percent < 0.0 { return 0.0; }
    percent
}

// The level of a reading at `percent` of its scale: `warning` from 50, `critical` from 80.
fn level_of(percent) {
    if percent < 50.0 {
        ""
    } else if percent < 80.0 {
        "warning"
    } else {
        "critical"
    }
}

fn percent_text(sys, percent) {
    sys.format.number(percent, 0) + "%"
}

// A tile: the plate of `label` over `value`. A warning colours the plate, a critical level the
// whole tile. `extra` may name one more class of the value and the tooltip text.
fn tile(ui, label, value, level, extra) {
    let plate = if level == "" { "label" } else { "label " + level };
    let node = #{
        class: if level == "critical" { "tile critical" } else { "tile" },
        children: [
            ui.text(#{ class: plate, text: label }),
            ui.text(#{ class: if "class" in extra { extra.class } else { "value" }, text: value })
        ]
    };
    if "tooltip" in extra {
        node.tooltip = ui.flex(#{ class: "tooltip", children: [ui.text(#{ text: extra.tooltip })] });
    }
    ui.flex(node)
}

// A tile of `used` bytes out of `total`, its text following the metric's mode.
fn usage_tile(ctx, label, mode, usage) {
    let percent = percent_of(usage.used, usage.total);
    let absolute = mode == "absolute";
    let value = if absolute { ctx.sys.format.bytes(usage.used) } else { percent_text(ctx.sys, percent) };
    let fact = usage.prefix + ctx.sys.format.bytes(usage.used) + " of " + ctx.sys.format.bytes(usage.total) + ".";
    if label == "RAM" && percent >= 80.0 {
        fact = ctx.sys.format.remark(fact, "close something.");
    }
    let extra = #{ class: if absolute { "value bytes" } else { "value" }, tooltip: fact };
    tile(ctx.ui, label, value, level_of(percent), extra)
}

fn cpu_row(ctx, s) {
    let mode = field(s.config, "cpu");
    if !is_enabled(ctx.config, "cpu", mode) { return (); }
    let cores = if s.per_core.len() > 1 { s.per_core.len() } else { 1 };
    let max = if mode == "percentage_nproc" { 100 * cores } else { 100 };
    tile(ctx.ui, "CPU", percent_text(ctx.sys, s.cpu_usage), level_of(percent_of(s.cpu_usage, max)), #{})
}

fn memory_row(ctx, s) {
    let mode = field(s.config, "memory");
    if !is_enabled(ctx.config, "memory", mode) || s.memory_total <= 0 { return (); }
    usage_tile(ctx, "RAM", mode, #{ used: s.memory_used, total: s.memory_total, prefix: "" })
}

fn swap_row(ctx, s) {
    let mode = field(s.config, "swap");
    if !is_enabled(ctx.config, "swap", mode) || s.swap_total <= 0 { return (); }
    usage_tile(ctx, "SWP", mode, #{ used: s.swap_used, total: s.swap_total, prefix: "" })
}

fn disk_row(ctx, s) {
    let mode = field(s.config, "disk");
    if !is_enabled(ctx.config, "disk", mode) { return (); }
    let mount = if "disk_mount" in s.config { s.config.disk_mount } else { "/" };
    for disk in s.disks {
        if disk.mount_point == mount && disk.total_bytes > 0 {
            return usage_tile(ctx, "DSK", mode, #{ used: disk.used_bytes, total: disk.total_bytes, prefix: mount + ": " });
        }
    }
    ()
}

// The level of `degrees`: against `temperature_max` when it is set, else `warning` from 70 °C
// and `critical` from 85 °C (158 and 185 °F).
fn temperature_level(degrees, fahrenheit, custom_max) {
    if custom_max != () {
        return level_of(percent_of(degrees, custom_max));
    }
    let warning = if fahrenheit { 158 } else { 70 };
    let critical = if fahrenheit { 185 } else { 85 };
    if degrees >= critical {
        "critical"
    } else if degrees >= warning {
        "warning"
    } else {
        ""
    }
}

fn temperature_row(ctx, s) {
    let mode = field(s.config, "temperature");
    let degrees = field(s, "temperature");
    if !is_enabled(ctx.config, "temperature", mode) || degrees == () { return (); }
    let fahrenheit = mode == "fahrenheit";
    let text = ctx.sys.format.number(degrees, 0) + if fahrenheit { "°F" } else { "°C" };
    tile(ctx.ui, "TMP", text, temperature_level(degrees, fahrenheit, ctx.custom_max), #{})
}

fn render(monitor) {
    if state == () || !("config" in state) {
        return ui.flex(#{ class: "container", children: [] });
    }
    // A Rhai function cannot see the script's globals, so the rows are handed what they read.
    let ctx = #{ ui: ui, sys: sys, config: config, custom_max: custom_max };
    let rows = [
        cpu_row(ctx, state),
        memory_row(ctx, state),
        swap_row(ctx, state),
        disk_row(ctx, state),
        temperature_row(ctx, state)
    ];
    rows.retain(|row| row != ());
    if rows.len() == 0 {
        return ui.flex(#{ class: "container", children: [] });
    }
    parts::card(ui, parts::band(ui, "SYSTEM"), rows)
}
