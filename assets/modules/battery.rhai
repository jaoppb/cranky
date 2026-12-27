import "options" as options;
import "parts" as parts;

let low = 20;
let critical = 10;
let show_percentage = true;
let battery = ();

// The option `name` when it is a number from 0 to 100, otherwise `()`. A Rhai function cannot see
// the globals of the script, so the caller logs the refusal.
fn percent_option(options, name) {
    if !(name in options) { return (); }
    let value = options[name];
    let kind = type_of(value);
    if (kind == "i64" || kind == "f64") && value >= 0 && value <= 100 { value } else { () }
}

fn init() {
    let options = if "options" in config { config.options } else if "module" in config { config["module"] } else { config };
    let new_low = percent_option(options, "low");
    let new_critical = percent_option(options, "critical");
    if new_low == () && "low" in options { sys.log.warn(options::rejected("battery", "low", options["low"], "a number from 0 to 100", low)); }
    if new_critical == () && "critical" in options { sys.log.warn(options::rejected("battery", "critical", options["critical"], "a number from 0 to 100", critical)); }
    let effective_low = if new_low == () { low } else { new_low };
    let effective_critical = if new_critical == () { critical } else { new_critical };
    if effective_critical > effective_low {
        // The pair would cross, so each option given is refused and keeps its default.
        if new_low != () { sys.log.warn("battery: option low = " + new_low.to_string() + " would put critical above low; keeping the default"); }
        if new_critical != () { sys.log.warn("battery: option critical = " + new_critical.to_string() + " would put critical above low; keeping the default"); }
    } else {
        low = effective_low;
        critical = effective_critical;
    }
    if "show_percentage" in options { show_percentage = options["show_percentage"]; }
}

fn metadata() {
    #{
        subscriptions: ["battery"],
        styles: ["parts", "battery"]
    }
}

fn toggle_popup(ctx) {
    sys.popup.toggle(ctx.monitor);
}

fn refresh() {
    battery = if "battery" in signals { signals.battery } else { () };
}

// The style class of the charge: charging wins over low and critical.
fn level_class(info, low, critical) {
    if info.state == "charging" { return "charging"; }
    if info.percentage <= critical { return "critical"; }
    if info.percentage <= low { return "warning"; }
    "normal"
}

// One icon per tenth of the charge, then the icon of a battery that is charging; a Rhai function
// cannot see the globals of the script, so they are here.
fn icon_for(info) {
    let level_icons = ["󰁺", "󰁻", "󰁼", "󰁽", "󰁾", "󰁿", "󰂀", "󰂁", "󰂂", "󰁹"];
    if info.state == "charging" { return "󰂄"; }
    let index = (info.percentage / 10.0).floor().to_int();
    if index > 9 { index = 9; }
    level_icons[index]
}

fn percent_text(sys, value) {
    sys.format.number(value, 0) + "%"
}

fn duration_text(sys, seconds) {
    let minutes = seconds / 60;
    if minutes < 60 { return minutes.to_string() + "m"; }
    (minutes / 60).to_string() + "h " + sys.format.pad(minutes % 60, 2) + "m"
}

// The time until the battery is empty or full, whichever it is heading for.
fn remaining_text(sys, info) {
    let seconds = info.time_to_empty;
    if info.state == "charging" { seconds = info.time_to_full; }
    if seconds == () { return sys.format.remark("unknown", "guess."); }
    duration_text(sys, seconds)
}

fn state_name(state) {
    switch state {
        "charging" => "charging",
        "discharging" => "discharging",
        "empty" => "empty",
        "full" => "full",
        "pending_charge" => "pending charge",
        "pending_discharge" => "pending discharge",
        _ => "unknown"
    }
}

// The class of the icon plate at each level; a normal charge has none.
fn plate_class(level) {
    switch level {
        "charging" => "ok",
        "warning" => "warning",
        "critical" => "critical",
        _ => ""
    }
}

// The cells of one popup row: a label and what it reads.
fn row(ui, label, value) {
    [ui.text(#{ class: "key", text: label }), ui.text(#{ class: "value", text: value })]
}

// The cells of every row, in one array, so that the grid keeps the values aligned.
fn popup_cells(ui, sys, info) {
    let cells = row(ui, "STATE", state_name(info.state));
    cells += row(ui, "LEFT", remaining_text(sys, info));
    cells += row(ui, "POWER", sys.format.number(info.power_draw_w, 1) + " W");
    if info.health_pct != () {
        cells += row(ui, "HEALTH", percent_text(sys, info.health_pct));
    }
    if info.devices.len() > 1 {
        for device in info.devices {
            cells += row(ui, device.name, percent_text(sys, device.percentage) + ", " + state_name(device.state));
        }
    }
    cells
}

// The tooltip's line: the charge, and what to do about it when it runs out. A charging battery
// reads as a normal one.
fn tooltip_line(sys, info, level) {
    let fact = "battery " + percent_text(sys, info.percentage) + ".";
    if level == "critical" {
        return sys.format.remark(fact + " plug it in.", "now would be good.");
    }
    if level == "warning" {
        return sys.format.remark(fact, "you knew.");
    }
    sys.format.remark(fact, "fine.")
}

fn render(monitor) {
    let info = battery;
    if info == () || !info.present {
        return ui.flex(#{ class: "container empty", children: [] });
    }

    let class = level_class(info, low, critical);
    let children = [parts::icon_plate(ui, plate_class(class), icon_for(info), ())];
    if show_percentage {
        children.push(ui.text(#{ class: "value", text: sys.format.number(info.percentage, 0) }));
    }

    let node = #{
        class: "container " + class,
        on_click: ui.action.script_call("toggle_popup"),
        children: children
    };
    if surface.orientation == "vertical" {
        let line = tooltip_line(sys, info, class);
        node.tooltip = ui.flex(#{ class: "tooltip", children: [ui.text(#{ text: line })] });
    }
    if sys.popup.is_open(monitor) {
        node.popup = ui.popup(#{
            content: ui.grid(#{ class: "popup frame", children: popup_cells(ui, sys, info) }),
            anchor: "bottom"
        });
    }
    ui.flex(node)
}
