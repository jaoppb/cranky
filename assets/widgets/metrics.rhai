let state = #{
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
};
let popup_monitors = #{};

fn init() {
}

fn metadata() {
    #{
        subscriptions: ["metrics", "processes"],
        styles: ["metrics"]
    }
}

fn get_monitor_key(mon) {
    if type_of(mon) == "string" {
        mon
    } else if type_of(mon) == "map" && "name" in mon {
        mon.name
    } else if type_of(mon) == "map" && "id" in mon {
        mon.id
    } else {
        "default"
    }
}

// The top processes are sampled only while some monitor shows the popup.
fn sync_process_watch(sys, popup_monitors) {
    sys.metrics.watch_processes(popup_monitors.len() > 0);
}

// A Rhai function cannot see the globals of the script, so the maps go in and out by value.
fn toggled(popups, key) {
    if key in popups {
        popups.remove(key);
    } else {
        popups[key] = true;
    }
    popups
}

fn toggle_popup(mon) {
    popup_monitors = toggled(popup_monitors, get_monitor_key(mon));
    sync_process_watch(sys, popup_monitors);
}

fn toggle_popup() {
    popup_monitors = toggled(popup_monitors, "default");
    sync_process_watch(sys, popup_monitors);
}

fn on_popup_dismiss(mon) {
    if mon == () || mon == "default" {
        popup_monitors = #{};
    } else {
        popup_monitors.remove(get_monitor_key(mon));
    }
    sync_process_watch(sys, popup_monitors);
}

fn on_popup_dismiss() {
    popup_monitors = #{};
    sync_process_watch(sys, popup_monitors);
}

fn refresh() {
    if "metrics" in signals && signals.metrics != () {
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
}

fn format_bytes(bytes) {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let i = 0;
    let amount = bytes.to_float();
    while amount >= 1024.0 && i < (units.len() - 1) {
        amount = amount / 1024.0;
        i += 1;
    }
    let rounded = (amount * 10.0).round() / 10.0;
    rounded.to_string() + " " + units[i]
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

fn usage_widget(label, mode, used, total) {
    if mode == "absolute" {
        return #{ type: "text", label: label, text: format_bytes(used) };
    }
    let percent = 0.0;
    if total > 0 {
        percent = (used.to_float() / total.to_float()) * 100.0;
    }
    #{ type: "bar", label: label, value: percent, max: 100.0 }
}

fn get_widgets(s, cfg) {
    let widgets = [];
    if s.config == () { return widgets; }

    if "cpu" in s.config && is_enabled("cpu", s.config.cpu, cfg) {
        let max = 100.0;
        if s.config.cpu == "percentage_nproc" {
            max = 100.0 * (if s.cores > 1 { s.cores } else { 1 }).to_float();
        }
        widgets.push(#{ type: "bar", label: "CPU", value: s.cpu, max: max });
    }

    if "memory" in s.config && is_enabled("memory", s.config.memory, cfg) {
        widgets.push(usage_widget("RAM", s.config.memory, s.ram_used, s.ram_total));
    }

    if "swap" in s.config && is_enabled("swap", s.config.swap, cfg) && s.swap_total > 0 {
        widgets.push(usage_widget("SWP", s.config.swap, s.swap_used, s.swap_total));
    }

    let mount = if "disk_mount" in s.config { s.config.disk_mount } else { "/" };
    let d = find_disk(s.disks, mount);
    if "disk" in s.config && is_enabled("disk", s.config.disk, cfg) && d != () {
        widgets.push(usage_widget("DSK", s.config.disk, d.used_bytes, d.total_bytes));
    }

    if "network" in s.config && is_enabled("network", s.config.network, cfg) {
        let text_val = "▼" + format_bytes(s.net_rx) + "/s ▲" + format_bytes(s.net_tx) + "/s";
        widgets.push(#{ type: "text", label: "NET", text: text_val });
    }

    if "temperature" in s.config && is_enabled("temperature", s.config.temperature, cfg) {
        let unit = if s.config.temperature == "celsius" { "°C" } else { "°F" };
        let value = if s.temp == () { "--" } else { ((s.temp * 10.0).round() / 10.0).to_string() };
        let text_val = value + unit;
        widgets.push(#{ type: "text", label: "TMP", text: text_val });
    }

    widgets
}

fn render(monitor) {
    if state.config == () {
        return ui.flex(#{ class: "container", children: [] });
    }
    
    let widgets = get_widgets(state, config);
    if widgets.len() == 0 {
        return ui.flex(#{ class: "container", children: [] });
    }

    let children = [];
    let orientation = if bar.orientation == "vertical" { "vertical" } else { "horizontal" };

    for w in widgets {
        let widget_children = [];
        widget_children.push(ui.text(#{
            class: "label",
            text: w.label,
        }));

        if w.type == "bar" {
            let percent = w.value / w.max * 100.0;
            if percent > 100.0 { percent = 100.0; }
            if percent < 0.0 { percent = 0.0; }
            widget_children.push(ui.progress(#{
                class: get_progress_class(percent),
                value: percent / 100.0,
                orientation: orientation
            }));
        } else if w.type == "text" {
            widget_children.push(ui.text(#{
                class: "value",
                text: w.text,
            }));
        }

        children.push(ui.flex(#{
            class: "item",
            children: widget_children
        }));
    }

    let node = #{
        class: "container",
        on_click: ui.action.script_call("toggle_popup"),
        children: children
    };
    if get_monitor_key(monitor) in popup_monitors || "default" in popup_monitors {
        node.popup = ui.popup(#{
            content: ui.widget("metrics_popup", "metrics_popup"),
            anchor: "bottom"
        });
    }
    ui.flex(node)
}
