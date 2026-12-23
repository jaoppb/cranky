import "options" as options;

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
        styles: ["card", "metrics_card"]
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

fn level_class(percent) {
    if percent < 50.0 {
        "progress"
    } else if percent < 80.0 {
        "progress warning"
    } else {
        "progress critical"
    }
}

fn percent_text(sys, percent) {
    sys.format.number(percent, 0) + "%"
}

fn metric_row(ui, label, percent, text) {
    let row = #{
        class: "row",
        children: [
            ui.text(#{ class: "label", text: label }),
            ui.progress(#{ class: level_class(percent), value: percent / 100.0 }),
            ui.text(#{ class: "value", text: text })
        ]
    };
    ui.flex(row)
}

// A row of `used` bytes out of `total`, its text following the metric's mode.
fn usage_row(ctx, label, mode, usage) {
    let percent = percent_of(usage.used, usage.total);
    let text = if mode == "absolute" { ctx.sys.format.bytes(usage.used) } else { percent_text(ctx.sys, percent) };
    let tooltip = usage.prefix + ctx.sys.format.bytes(usage.used) + " / " + ctx.sys.format.bytes(usage.total);
    let row = #{
        class: "row",
        children: [
            ctx.ui.text(#{ class: "label", text: label }),
            ctx.ui.progress(#{ class: level_class(percent), value: percent / 100.0 }),
            ctx.ui.text(#{ class: "value", text: text })
        ],
        tooltip: ctx.ui.flex(#{ class: "tooltip", children: [ctx.ui.text(#{ text: tooltip })] })
    };
    ctx.ui.flex(row)
}

fn cpu_row(ctx, s) {
    let mode = field(s.config, "cpu");
    if !is_enabled(ctx.config, "cpu", mode) { return (); }
    let cores = if s.per_core.len() > 1 { s.per_core.len() } else { 1 };
    let max = if mode == "percentage_nproc" { 100 * cores } else { 100 };
    metric_row(ctx.ui, "CPU", percent_of(s.cpu_usage, max), percent_text(ctx.sys, s.cpu_usage))
}

fn memory_row(ctx, s) {
    let mode = field(s.config, "memory");
    if !is_enabled(ctx.config, "memory", mode) || s.memory_total <= 0 { return (); }
    usage_row(ctx, "RAM", mode, #{ used: s.memory_used, total: s.memory_total, prefix: "" })
}

fn swap_row(ctx, s) {
    let mode = field(s.config, "swap");
    if !is_enabled(ctx.config, "swap", mode) || s.swap_total <= 0 { return (); }
    usage_row(ctx, "SWP", mode, #{ used: s.swap_used, total: s.swap_total, prefix: "" })
}

fn disk_row(ctx, s) {
    let mode = field(s.config, "disk");
    if !is_enabled(ctx.config, "disk", mode) { return (); }
    let mount = if "disk_mount" in s.config { s.config.disk_mount } else { "/" };
    for disk in s.disks {
        if disk.mount_point == mount && disk.total_bytes > 0 {
            return usage_row(ctx, "DSK", mode, #{ used: disk.used_bytes, total: disk.total_bytes, prefix: mount + ": " });
        }
    }
    ()
}

fn temperature_row(ctx, s) {
    let mode = field(s.config, "temperature");
    let degrees = field(s, "temperature");
    if !is_enabled(ctx.config, "temperature", mode) || degrees == () { return (); }
    let fahrenheit = mode == "fahrenheit";
    let max = if ctx.custom_max != () { ctx.custom_max } else if fahrenheit { 212 } else { 100 };
    let text = ctx.sys.format.number(degrees, 0) + if fahrenheit { "°F" } else { "°C" };
    metric_row(ctx.ui, "TMP", percent_of(degrees, max), text)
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
    ui.flex(#{ class: "card", children: rows })
}
