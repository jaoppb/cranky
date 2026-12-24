// The state of a module with no data yet.
fn empty_state() {
    #{
        cpu: 0.0,
        cores: 0,
        ram_used: 0,
        ram_total: 0,
        swap_used: 0,
        swap_total: 0,
        net_tx: 0,
        net_rx: 0,
        temp: 0.0,
        disks: [],
        config: ()
    }
}

let state = empty_state();

fn init() {
}

fn metadata() {
    #{
        subscriptions: ["metrics", "processes"],
        styles: ["metrics"]
    }
}

// The top processes are sampled only while some monitor shows the popup.
fn sync_process_watch(sys) {
    sys.metrics.watch_processes(sys.popup.any_open());
}

fn toggle_popup(ctx) {
    sys.popup.toggle(ctx.monitor);
    sync_process_watch(sys);
}

// The popup is already closed by the time this runs.
fn on_popup_dismiss(ctx) {
    sync_process_watch(sys);
}

fn refresh() {
    if !("metrics" in signals) || signals.metrics == () {
        state = empty_state();
        return;
    }
    let m = signals.metrics;
    state.cpu = m.cpu_usage;
    state.cores = m.per_core.len();
    state.ram_used = m.memory_used;
    state.ram_total = m.memory_total;
    state.swap_used = m.swap_used;
    state.swap_total = m.swap_total;
    state.net_tx = m.network_tx;
    state.net_rx = m.network_rx;
    state.temp = if "temperature" in m { m.temperature } else { () };
    state.disks = m.disks;
    state.config = m.config;
}

fn find_disk(disks, mount) {
    for disk in disks {
        if disk.mount_point == mount {
            return disk;
        }
    }
    ()
}

fn get_progress_class(percent) {
    if percent < 50.0 {
        return "progress";
    } else if percent < 80.0 {
        return "progress warning";
    } else {
        return "progress critical";
    }
}

fn is_enabled(metric_name, global_mode, cfg) {
    let options = if "options" in cfg { cfg.options } else if "module" in cfg { cfg["module"] } else { cfg };
    if metric_name in options && options[metric_name] == false {
        return false;
    }
    if global_mode == () || global_mode == "disabled" {
        return false;
    }
    true
}

// A vertical bar holds five characters, so a reading there keeps a rounded number and the first
// letter of its unit, in the next unit up when that is still too long.
fn compact_bytes(sys, prefix, bytes, room) {
    let units = ["B", "K", "M", "G", "T"];
    let amount = bytes.to_float();
    let unit = 0;
    while amount >= 1024.0 && unit < units.len() - 1 {
        amount /= 1024.0;
        unit += 1;
    }
    let text = sys.format.number(amount, 0) + units[unit];
    // Rounding can reach 1024, which belongs to the next unit too.
    if (text.len() > room || text.starts_with("1024")) && unit < units.len() - 1 {
        text = sys.format.number(amount / 1024.0, 1) + units[unit + 1];
    }
    prefix + text
}

fn usage_reading(sys, reading, used, total) {
    let label = reading.label;
    if reading.mode == "absolute" {
        let text = if reading.vertical {
            compact_bytes(sys, "", used, 5)
        } else {
            sys.format.bytes(used)
        };
        return #{ type: "text", label: label, lines: [text] };
    }
    let percent = 0.0;
    if total > 0 {
        percent = (used.to_float() / total.to_float()) * 100.0;
    }
    #{ type: "bar", label: label, value: percent, max: 100.0 }
}

fn get_readings(sys, s, cfg) {
    let readings = [];
    if s.config == () { return readings; }

    if "cpu" in s.config && is_enabled("cpu", s.config.cpu, cfg) {
        let max = 100.0;
        if s.config.cpu == "percentage_nproc" {
            max = 100.0 * (if s.cores > 1 { s.cores } else { 1 }).to_float();
        }
        readings.push(#{ type: "bar", label: "CPU", value: s.cpu, max: max });
    }

    if "memory" in s.config && is_enabled("memory", s.config.memory, cfg) {
        readings.push(usage_reading(sys, #{ label: "RAM", mode: s.config.memory, vertical: s.vertical }, s.ram_used, s.ram_total));
    }

    if "swap" in s.config && is_enabled("swap", s.config.swap, cfg) && s.swap_total > 0 {
        readings.push(usage_reading(sys, #{ label: "SWP", mode: s.config.swap, vertical: s.vertical }, s.swap_used, s.swap_total));
    }

    let mount = if "disk_mount" in s.config { s.config.disk_mount } else { "/" };
    let d = find_disk(s.disks, mount);
    if "disk" in s.config && is_enabled("disk", s.config.disk, cfg) && d != () {
        readings.push(usage_reading(sys, #{ label: "DSK", mode: s.config.disk, vertical: s.vertical }, d.used_bytes, d.total_bytes));
    }

    if "network" in s.config && is_enabled("network", s.config.network, cfg) {
        // The arrow takes one of a vertical bar's five characters.
        let lines = if s.vertical {
            [compact_bytes(sys, "▼", s.net_rx, 4), compact_bytes(sys, "▲", s.net_tx, 4)]
        } else {
            ["▼" + sys.format.bytes(s.net_rx) + "/s ▲" + sys.format.bytes(s.net_tx) + "/s"]
        };
        readings.push(#{ type: "text", label: "NET", lines: lines });
    }

    if "temperature" in s.config && is_enabled("temperature", s.config.temperature, cfg) {
        let unit = if s.vertical { "°" } else if s.config.temperature == "celsius" { "°C" } else { "°F" };
        let decimals = if s.vertical { 0 } else { 1 };
        let value = if s.temp == () { "--" } else { sys.format.number(s.temp, decimals) };
        readings.push(#{ type: "text", label: "TMP", lines: [value + unit] });
    }

    readings
}

fn render(monitor) {
    if state.config == () {
        return ui.flex(#{ class: "container", children: [] });
    }
    
    let shown = state;
    shown.vertical = bar.orientation == "vertical";
    let readings = get_readings(sys, shown, config);
    if readings.len() == 0 {
        return ui.flex(#{ class: "container", children: [] });
    }

    let children = [];
    let orientation = if bar.orientation == "vertical" { "vertical" } else { "horizontal" };

    for w in readings {
        let reading_children = [];
        reading_children.push(ui.text(#{
            class: "label",
            text: w.label,
        }));

        if w.type == "bar" {
            let percent = w.value / w.max * 100.0;
            if percent > 100.0 { percent = 100.0; }
            if percent < 0.0 { percent = 0.0; }
            reading_children.push(ui.progress(#{
                class: get_progress_class(percent),
                value: percent / 100.0,
                orientation: orientation
            }));
        } else if w.type == "text" {
            for line in w.lines {
                reading_children.push(ui.text(#{
                    class: "value",
                    text: line,
                }));
            }
        }

        children.push(ui.flex(#{
            class: "item",
            children: reading_children
        }));
    }

    let node = #{
        class: "container",
        on_click: ui.action.script_call("toggle_popup"),
        children: children
    };
    if sys.popup.is_open(monitor) {
        node.popup = ui.popup(#{
            content: ui.load_module("metrics_popup", "metrics_popup"),
            anchor: "bottom"
        });
    }
    ui.flex(node)
}
