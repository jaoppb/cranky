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
        styles: ["parts", "metrics"]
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

// The class a reading takes at `value`: `warning` from `warning` up, `critical` from `critical`,
// and "" below.
fn level_of(value, warning, critical) {
    if value >= critical {
        "critical"
    } else if value >= warning {
        "warning"
    } else {
        ""
    }
}

// A usage reading: the text `amount` under the class its share of `percent` gives it.
fn percent_reading(sys, label, percent, amount) {
    #{ label: label, level: level_of(percent, 50.0, 80.0), lines: [sys.format.number(amount, 0)] }
}

// The temperature of `s` in its scale, with the levels of the dashboard: 70 and 85 °C, 158 and
// 185 °F.
fn temperature_reading(sys, s) {
    let celsius = s.config.temperature == "celsius";
    let unit = if s.vertical { "°" } else if celsius { "°C" } else { "°F" };
    let decimals = if s.vertical { 0 } else { 1 };
    let value = "--";
    let level = "";
    if s.temp != () {
        value = sys.format.number(s.temp, decimals);
        level = if celsius { level_of(s.temp, 70.0, 85.0) } else { level_of(s.temp, 158.0, 185.0) };
    }
    #{ label: "TMP", level: level, lines: [value + unit] }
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

// A vertical bar holds four characters, so a reading there keeps a rounded number and the first
// letter of its unit, in the next unit up when that is still too long.
fn compact_bytes(sys, bytes) {
    let units = ["B", "K", "M", "G", "T"];
    let amount = bytes.to_float();
    let unit = 0;
    while amount >= 1024.0 && unit < units.len() - 1 {
        amount /= 1024.0;
        unit += 1;
    }
    let text = sys.format.number(amount, 0) + units[unit];
    // Rounding can reach 1024, which belongs to the next unit too.
    if (text.len() > 4 || text.starts_with("1024")) && unit < units.len() - 1 {
        text = sys.format.number(amount / 1024.0, 1) + units[unit + 1];
    }
    text
}

fn usage_reading(sys, reading, used, total) {
    let label = reading.label;
    if reading.mode == "absolute" {
        let text = if reading.vertical {
            compact_bytes(sys, used)
        } else {
            sys.format.bytes(used)
        };
        return #{ label: label, level: "", lines: [text] };
    }
    let percent = 0.0;
    if total > 0 {
        percent = (used.to_float() / total.to_float()) * 100.0;
    }
    percent_reading(sys, label, percent, percent)
}

fn get_readings(sys, s, cfg) {
    let readings = [];
    if s.config == () { return readings; }

    if "cpu" in s.config && is_enabled("cpu", s.config.cpu, cfg) {
        let max = 100.0;
        if s.config.cpu == "percentage_nproc" {
            max = 100.0 * (if s.cores > 1 { s.cores } else { 1 }).to_float();
        }
        // `percentage_nproc` writes the sum over the cores, and its level follows the share of all.
        readings.push(percent_reading(sys, "CPU", s.cpu / max * 100.0, s.cpu));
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
        // In a vertical bar an arrow beside a reading would not fit, so each takes a line.
        let lines = if s.vertical {
            ["󰜮", compact_bytes(sys, s.net_rx), "󰜷", compact_bytes(sys, s.net_tx)]
        } else {
            ["󰜮 " + sys.format.bytes(s.net_rx) + "/s 󰜷 " + sys.format.bytes(s.net_tx) + "/s"]
        };
        readings.push(#{ label: "NET", level: "", lines: lines });
    }

    if "temperature" in s.config && is_enabled("temperature", s.config.temperature, cfg) {
        readings.push(temperature_reading(sys, s));
    }

    readings
}

fn render(monitor) {
    if state.config == () {
        return ui.flex(#{ class: "container", children: [] });
    }
    
    let shown = state;
    shown.vertical = surface.orientation == "vertical";
    let readings = get_readings(sys, shown, config);
    if readings.len() == 0 {
        return ui.flex(#{ class: "container", children: [] });
    }

    let children = [];
    for w in readings {
        let reading_children = [ui.text(#{ class: "label", text: w.label })];
        for line in w.lines {
            reading_children.push(ui.text(#{ class: "value", text: line }));
        }
        let class = if w.level == "" { "item" } else { "item " + w.level };
        children.push(ui.flex(#{ class: class, children: reading_children }));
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
