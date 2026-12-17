let state = ();
let sort = ();

fn init() {
}

fn metadata() {
    #{
        subscriptions: ["metrics"],
        styles: ["metrics_popup"]
    }
}

fn refresh() {
    state = if "metrics" in signals { signals.metrics } else { () };
}

// The list the processes are shown by: what the user last picked, else `process_sort`.
fn current_sort(sort, state) {
    if sort != () { return sort; }
    if state != () && "process_sort" in state.config { return state.config.process_sort; }
    "cpu"
}

fn toggle_sort(ctx) {
    if current_sort(sort, state) == "cpu" {
        sort = "memory";
    } else {
        sort = "cpu";
    }
}

// One decimal, as the Lua widget prints it with `%.1f`.
fn one_decimal(value) {
    let negative = value < 0.0;
    let tenths = (value.abs() * 10.0 + 0.5).floor().to_int();
    let text = (tenths / 10).to_string() + "." + (tenths % 10).to_string();
    if negative { "-" + text } else { text }
}

fn whole(value) {
    (value + 0.5).floor().to_int().to_string()
}

fn format_bytes(bytes) {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let i = 0;
    let amount = bytes.to_float();
    while amount >= 1024.0 && i < (units.len() - 1) {
        amount = amount / 1024.0;
        i += 1;
    }
    one_decimal(amount) + " " + units[i]
}

fn percent_of(used, total) {
    if total <= 0.0 { return 0.0; }
    let percent = used / total * 100.0;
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

fn title(ui, text) {
    ui.text(#{ class: "title", text: text })
}

fn bar_row(ui, label, percent, value_text) {
    ui.flex(#{
        class: "row",
        children: [
            ui.text(#{ class: "label", text: label }),
            ui.progress(#{ class: level_class(percent), value: percent / 100.0 }),
            ui.text(#{ class: "value", text: value_text })
        ]
    })
}

fn text_row(ui, label, value_text) {
    ui.flex(#{
        class: "row",
        children: [
            ui.text(#{ class: "label", text: label }),
            ui.text(#{ class: "value", text: value_text })
        ]
    })
}

fn cpu_rows(ui, s) {
    if s.config.cpu == "disabled" { return []; }
    let rows = [title(ui, "CPU")];
    let scale = 100.0;
    if s.config.cpu == "percentage_nproc" {
        scale = 100.0 * (if s.per_core.len() > 1 { s.per_core.len() } else { 1 }).to_float();
    }
    rows.push(bar_row(ui, "All", percent_of(s.cpu_usage, scale), whole(s.cpu_usage) + "%"));
    let index = 0;
    for usage in s.per_core {
        rows.push(bar_row(ui, index.to_string(), percent_of(usage, 100.0), whole(usage) + "%"));
        index += 1;
    }
    rows
}

fn usage_row(ui, label, used, total) {
    let text = format_bytes(used) + " / " + format_bytes(total);
    bar_row(ui, label, percent_of(used.to_float(), total.to_float()), text)
}

fn memory_rows(ui, s) {
    let rows = [title(ui, "Memory"), usage_row(ui, "RAM", s.memory_used, s.memory_total)];
    if s.swap_total > 0 {
        rows.push(usage_row(ui, "SWP", s.swap_used, s.swap_total));
    }
    rows
}

fn process_row(ui, process) {
    ui.flex(#{
        class: "process",
        children: [
            ui.text(#{ class: "pid", text: process.pid.to_string() }),
            ui.text(#{ class: "name", text: process.name }),
            ui.text(#{ class: "value", text: one_decimal(process.cpu) + "%" }),
            ui.text(#{ class: "value", text: format_bytes(process.memory_bytes) })
        ]
    })
}

fn process_rows(ui, s, by) {
    let list = if by == "memory" { s.processes.by_memory } else { s.processes.by_cpu };
    let label = if by == "memory" { "MEM" } else { "CPU" };
    let rows = [ui.text(#{
        class: "sort",
        text: "Processes (sorted by " + label + ")",
        on_click: ui.action.script_call("toggle_sort")
    })];
    if list == () { list = []; }
    for process in list {
        rows.push(process_row(ui, process));
    }
    if rows.len() == 1 {
        rows.push(text_row(ui, "", "Sampling…"));
    }
    rows
}

fn disk_rows(ui, s) {
    if s.disks.len() == 0 { return []; }
    let rows = [title(ui, "Disks")];
    for disk in s.disks {
        rows.push(usage_row(ui, disk.mount_point, disk.used_bytes, disk.total_bytes));
    }
    rows
}

fn network_rows(ui, s) {
    if s.interfaces.len() == 0 { return []; }
    let rows = [title(ui, "Network")];
    for interface in s.interfaces {
        let text = "▼" + format_bytes(interface.rx) + "/s ▲" + format_bytes(interface.tx) + "/s";
        rows.push(text_row(ui, interface.name, text));
    }
    rows
}

fn sensor_rows(ui, s) {
    if s.sensors.len() == 0 { return []; }
    let unit = if s.config.temperature == "fahrenheit" { "°F" } else { "°C" };
    let rows = [title(ui, "Sensors")];
    for sensor in s.sensors {
        rows.push(text_row(ui, sensor.label, one_decimal(sensor.temperature) + unit));
    }
    rows
}

fn render(monitor) {
    if state == () {
        return ui.flex(#{ class: "root", children: [] });
    }
    let rows = [];
    rows += cpu_rows(ui, state);
    rows += memory_rows(ui, state);
    rows += process_rows(ui, state, current_sort(sort, state));
    rows += disk_rows(ui, state);
    rows += network_rows(ui, state);
    rows += sensor_rows(ui, state);
    ui.flex(#{ class: "root", children: rows })
}
