import "parts" as parts;

let state = ();
let sort = ();

fn init() {
}

fn metadata() {
    #{
        subscriptions: ["metrics"],
        styles: ["card", "parts", "metrics_popup"]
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

fn percent_of(used, total) {
    if total <= 0.0 { return 0.0; }
    let percent = used / total * 100.0;
    if percent > 100.0 { return 100.0; }
    if percent < 0.0 { return 0.0; }
    percent
}

// The classes of `base` with the level of `percent`: `warning` from 50, `critical` from 80.
fn levelled(base, percent) {
    if percent < 50.0 {
        base
    } else if percent < 80.0 {
        base + " warning"
    } else {
        base + " critical"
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

fn bar_row(ui, label, percent, value_text) {
    ui.flex(#{
        class: "row",
        children: [
            ui.text(#{ class: levelled("label", percent), text: label }),
            ui.progress(#{ class: levelled("progress", percent), value: percent / 100.0 }),
            ui.text(#{ class: "value", text: value_text })
        ]
    })
}

// A key and its value at both ends of the card; `level` is one more class of the key, or `""`.
fn pair_row(ui, key, value_text, level) {
    ui.flex(#{
        class: "pair",
        children: [
            ui.text(#{ class: if level == "" { "label key" } else { "label key " + level }, text: key }),
            ui.text(#{ class: "value", text: value_text })
        ]
    })
}

// A heading band over a body of `rows`, the two nodes a section adds to its card.
fn section(ui, band, class_name, rows) {
    [band, ui.flex(#{ class: "body " + class_name, children: rows })]
}

fn cpu_rows(ui, sys, s) {
    if s.config.cpu == "disabled" { return []; }
    let scale = 100.0;
    if s.config.cpu == "percentage_nproc" {
        scale = 100.0 * (if s.per_core.len() > 1 { s.per_core.len() } else { 1 }).to_float();
    }
    let cores = [];
    let index = 0;
    for usage in s.per_core {
        cores.push(bar_row(ui, index.to_string(), percent_of(usage, 100.0), sys.format.number(usage, 0) + "%"));
        index += 1;
    }
    let grid_class = if s.per_core.len() > 16 { "cores wide" } else { "cores" };
    let overall = bar_row(ui, "ALL", percent_of(s.cpu_usage, scale), sys.format.number(s.cpu_usage, 0) + "%");
    section(ui, parts::band(ui, "CPU"), "cpu", [overall, ui.grid(#{ class: grid_class, children: cores })])
}

fn usage_row(ui, sys, label, used, total) {
    let text = sys.format.bytes(used) + " / " + sys.format.bytes(total);
    bar_row(ui, label, percent_of(used.to_float(), total.to_float()), text)
}

fn memory_rows(ui, sys, s) {
    let rows = [usage_row(ui, sys, "RAM", s.memory_used, s.memory_total)];
    if s.swap_total > 0 {
        rows.push(usage_row(ui, sys, "SWP", s.swap_used, s.swap_total));
    }
    section(ui, parts::band(ui, "MEMORY"), "memory", rows)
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

fn process_rows(ui, sys, s, by) {
    let list = if by == "memory" { s.processes.by_memory } else { s.processes.by_cpu };
    let chip = ui.text(#{
        class: "chip",
        text: if by == "memory" { "BY MEM" } else { "BY CPU" },
        on_click: ui.action.script_call("toggle_sort")
    });
    let rows = [process_row(ui, ["PID", "NAME", "CPU", "MEM"], "process heading")];
    if list == () { list = []; }
    for process in list {
        let cells = [
            process.pid.to_string(),
            sys.format.truncate(process.name, name_chars()),
            sys.format.number(process.cpu, 1) + "%",
            sys.format.bytes(process.memory_bytes)
        ];
        rows.push(process_row(ui, cells, "process"));
    }
    if rows.len() == 1 {
        rows.push(ui.text(#{ class: "empty", text: sys.format.remark("sampling.", "hold on.") }));
    }
    section(ui, parts::band(ui, "PROCESSES", [chip]), "processes", rows)
}

// The longest mount the usual label column holds; a longer one widens the column of every disk.
fn short_label_chars() { 6 }

fn disk_rows(ui, sys, s) {
    if s.disks.len() == 0 { return []; }
    let rows = [];
    let long = false;
    for disk in s.disks {
        let mount = short_mount(disk.mount_point);
        long = long || mount.len() > short_label_chars();
        rows.push(usage_row(ui, sys, mount, disk.used_bytes, disk.total_bytes));
    }
    section(ui, parts::band(ui, "DISKS"), if long { "disks long" } else { "disks" }, rows)
}

fn network_rows(ui, sys, s) {
    if s.interfaces.len() == 0 { return []; }
    let rows = [];
    for interface in s.interfaces {
        let text = "󰜮" + sys.format.bytes(interface.rx) + "/s 󰜷" + sys.format.bytes(interface.tx) + "/s";
        rows.push(pair_row(ui, interface.name, text, ""));
    }
    section(ui, parts::band(ui, "NETWORK"), "network", rows)
}

// The level of a temperature: `warning` from 70 °C, `critical` from 85 °C (158 and 185 °F).
fn temperature_level(degrees, fahrenheit) {
    let warning = if fahrenheit { 158.0 } else { 70.0 };
    let critical = if fahrenheit { 185.0 } else { 85.0 };
    if degrees >= critical {
        "critical"
    } else if degrees >= warning {
        "warning"
    } else {
        ""
    }
}

fn sensor_rows(ui, sys, s) {
    if s.sensors.len() == 0 { return []; }
    let fahrenheit = s.config.temperature == "fahrenheit";
    let unit = if fahrenheit { "°F" } else { "°C" };
    let rows = [];
    for sensor in s.sensors {
        let text = sys.format.number(sensor.temperature, 1) + unit;
        rows.push(pair_row(ui, sensor.label, text, temperature_level(sensor.temperature, fahrenheit)));
    }
    section(ui, parts::band(ui, "SENSORS"), "sensors", rows)
}

// A card of `rows`, added to `cards` unless it has none.
fn add_card(ui, cards, rows) {
    if rows.len() > 0 {
        cards.push(ui.flex(#{ class: "card banded", children: rows }));
    }
    cards
}

fn render(monitor) {
    if state == () {
        return ui.grid(#{ class: "root frame", children: [] });
    }
    let cards = [];
    cards = add_card(ui, cards, cpu_rows(ui, sys, state));
    cards = add_card(ui, cards, memory_rows(ui, sys, state) + disk_rows(ui, sys, state));
    cards = add_card(ui, cards, process_rows(ui, sys, state, current_sort(sort, state)));
    cards = add_card(ui, cards, network_rows(ui, sys, state) + sensor_rows(ui, sys, state));
    ui.grid(#{ class: "root frame", children: cards })
}
