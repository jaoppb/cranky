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

// The longest a mount path is shown, in characters, the `…` included.
fn mount_chars() { 14 }

// The longest a process name is shown, in characters, the `…` included.
fn name_chars() { 16 }

fn blank(ch) {
    ch == ' ' || ch == '\t'
}

// `tail` without the whitespace at its start, or right after its leading `/`.
fn trim_cut(tail) {
    let lead = if tail.len() > 0 && tail[0] == '/' { "/" } else { "" };
    let rest = tail.sub_string(lead.len());
    while rest.len() > 0 && blank(rest[0]) {
        rest = rest.sub_string(1);
    }
    lead + rest
}

// `path` cut from the front to `mount_chars()` characters: whole leading components go first, then
// characters of the last one; the cut starts with `…`, and whitespace at the cut is dropped.
fn short_mount(path) {
    if path.len() <= mount_chars() { return path; }
    let index = 1;
    while index < path.len() {
        if path[index] == '/' && path.len() - index < mount_chars() {
            return "…" + trim_cut(path.sub_string(index));
        }
        index += 1;
    }
    "…" + trim_cut(path.sub_string(path.len() - (mount_chars() - 1)))
}

// `name` cut from the end to `name_chars()` characters, ending in `…` without whitespace before it.
fn short_name(name) {
    if name.len() <= name_chars() { return name; }
    let head = name.sub_string(0, name_chars() - 1);
    while head.len() > 0 && blank(head[head.len() - 1]) {
        head = head.sub_string(0, head.len() - 1);
    }
    head + "…"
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

// A key and its value at both ends of the card.
fn pair_row(ui, key, value_text, value_class) {
    ui.flex(#{
        class: "pair",
        children: [
            ui.text(#{ class: "key", text: key }),
            ui.text(#{ class: value_class, text: value_text })
        ]
    })
}

fn cpu_rows(ui, s) {
    if s.config.cpu == "disabled" { return []; }
    let scale = 100.0;
    if s.config.cpu == "percentage_nproc" {
        scale = 100.0 * (if s.per_core.len() > 1 { s.per_core.len() } else { 1 }).to_float();
    }
    let cores = [];
    let index = 0;
    for usage in s.per_core {
        cores.push(bar_row(ui, index.to_string(), percent_of(usage, 100.0), whole(usage) + "%"));
        index += 1;
    }
    let grid_class = if s.per_core.len() > 16 { "cores wide" } else { "cores" };
    [
        title(ui, "CPU"),
        bar_row(ui, "All", percent_of(s.cpu_usage, scale), whole(s.cpu_usage) + "%"),
        ui.grid(#{ class: grid_class, children: cores })
    ]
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

fn process_row(ui, cells, row_class) {
    ui.flex(#{
        class: row_class,
        children: [
            ui.text(#{ class: "pid", text: cells[0] }),
            ui.text(#{ class: "name", text: cells[1] }),
            ui.text(#{ class: "cpu", text: cells[2] }),
            ui.text(#{ class: "mem", text: cells[3] })
        ]
    })
}

fn process_rows(ui, s, by) {
    let list = if by == "memory" { s.processes.by_memory } else { s.processes.by_cpu };
    let header = ui.flex(#{
        class: "header",
        children: [
            title(ui, "Processes"),
            ui.text(#{
                class: "sort",
                text: if by == "memory" { "by MEM" } else { "by CPU" },
                on_click: ui.action.script_call("toggle_sort")
            })
        ]
    });
    let rows = [header, process_row(ui, ["PID", "Name", "CPU", "MEM"], "process heading")];
    if list == () { list = []; }
    for process in list {
        let cells = [
            process.pid.to_string(),
            short_name(process.name),
            one_decimal(process.cpu) + "%",
            format_bytes(process.memory_bytes)
        ];
        rows.push(process_row(ui, cells, "process"));
    }
    if rows.len() == 2 {
        rows.push(ui.text(#{ class: "empty", text: "Sampling…" }));
    }
    rows
}

fn disk_rows(ui, s) {
    if s.disks.len() == 0 { return []; }
    let rows = [title(ui, "Disks")];
    for disk in s.disks {
        rows.push(usage_row(ui, short_mount(disk.mount_point), disk.used_bytes, disk.total_bytes));
    }
    rows
}

fn network_rows(ui, s) {
    if s.interfaces.len() == 0 { return []; }
    let rows = [title(ui, "Network")];
    for interface in s.interfaces {
        let text = "▼" + format_bytes(interface.rx) + "/s ▲" + format_bytes(interface.tx) + "/s";
        rows.push(pair_row(ui, interface.name, text, "value"));
    }
    rows
}

// The class of a temperature: `warning` from 70 °C, `critical` from 85 °C (158 and 185 °F).
fn temperature_class(degrees, fahrenheit) {
    let warning = if fahrenheit { 158.0 } else { 70.0 };
    let critical = if fahrenheit { 185.0 } else { 85.0 };
    if degrees >= critical {
        "value critical"
    } else if degrees >= warning {
        "value warning"
    } else {
        "value"
    }
}

fn sensor_rows(ui, s) {
    if s.sensors.len() == 0 { return []; }
    let fahrenheit = s.config.temperature == "fahrenheit";
    let unit = if fahrenheit { "°F" } else { "°C" };
    let rows = [title(ui, "Sensors")];
    for sensor in s.sensors {
        let text = one_decimal(sensor.temperature) + unit;
        rows.push(pair_row(ui, sensor.label, text, temperature_class(sensor.temperature, fahrenheit)));
    }
    rows
}

// A card of `rows`, added to `cards` unless it has none.
fn add_card(ui, cards, rows) {
    if rows.len() > 0 {
        cards.push(ui.flex(#{ class: "card", children: rows }));
    }
    cards
}

fn render(monitor) {
    if state == () {
        return ui.grid(#{ class: "root", children: [] });
    }
    let cards = [];
    cards = add_card(ui, cards, cpu_rows(ui, state));
    cards = add_card(ui, cards, memory_rows(ui, state) + disk_rows(ui, state));
    cards = add_card(ui, cards, process_rows(ui, state, current_sort(sort, state)));
    cards = add_card(ui, cards, network_rows(ui, state) + sensor_rows(ui, state));
    ui.grid(#{ class: "root", children: cards })
}
