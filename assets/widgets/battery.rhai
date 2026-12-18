let low = 20;
let critical = 10;
let show_percentage = true;
let battery = ();
let popup_monitors = #{};

// The option `name` when it is a number from 0 to 100, otherwise `()`. A Rhai function cannot see
// the globals of the script, so the caller logs the refusal.
fn percent_option(options, name) {
    if !(name in options) { return (); }
    let value = options[name];
    let kind = type_of(value);
    if (kind == "i64" || kind == "f64") && value >= 0 && value <= 100 { value } else { () }
}

fn rejected(name, value, kept) {
    "battery: option " + name + " = " + value.to_string() + " is not a number from 0 to 100; keeping " + kept.to_string()
}

fn init() {
    popup_monitors = #{};
    let options = if "options" in config { config.options } else if "module" in config { config["module"] } else { config };
    let new_low = percent_option(options, "low");
    let new_critical = percent_option(options, "critical");
    if new_low == () && "low" in options { sys.log.warn(rejected("low", options["low"], low)); }
    if new_critical == () && "critical" in options { sys.log.warn(rejected("critical", options["critical"], critical)); }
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
        styles: ["battery"]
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
        mon.to_string()
    }
}

fn toggle_popup(ctx) {
    let mon = ctx.monitor;
    let key = get_monitor_key(mon);
    if key in popup_monitors {
        popup_monitors.remove(key);
    } else {
        popup_monitors[key] = true;
    }
}

fn on_popup_dismiss(ctx) {
    let key = get_monitor_key(ctx.monitor);
    if key in popup_monitors {
        popup_monitors.remove(key);
    }
}

fn refresh() {
    battery = if "battery" in signals { signals.battery } else { () };
}

// The style class of the charge: charging wins over low and critical.
fn level_class(info, low, critical) {
    if info.state == "charging" { return "charging"; }
    if info.percentage <= critical { return "critical"; }
    if info.percentage <= low { return "low"; }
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

fn percent_text(value) {
    (value + 0.5).floor().to_int().to_string() + "%"
}

fn pad(value, width) {
    let text = value.to_string();
    while text.len() < width { text = "0" + text; }
    text
}

fn duration_text(seconds) {
    let minutes = seconds / 60;
    if minutes < 60 { return minutes.to_string() + "m"; }
    (minutes / 60).to_string() + "h " + pad(minutes % 60, 2) + "m"
}

// The time until the battery is empty or full, whichever it is heading for.
fn remaining_text(info) {
    let seconds = info.time_to_empty;
    if info.state == "charging" { seconds = info.time_to_full; }
    if seconds == () { return "Unknown"; }
    duration_text(seconds)
}

fn state_name(state) {
    switch state {
        "charging" => "Charging",
        "discharging" => "Discharging",
        "empty" => "Empty",
        "full" => "Fully charged",
        "pending_charge" => "Pending charge",
        "pending_discharge" => "Pending discharge",
        _ => "Unknown"
    }
}

// One decimal, as the Lua widget prints it with `%.1f`.
fn watts_text(value) {
    let tenths = (value * 10.0 + 0.5).floor().to_int();
    (tenths / 10).to_string() + "." + (tenths % 10).to_string()
}

fn row(ui, text) {
    ui.text(#{ class: "row", text: text })
}

fn popup_rows(ui, info) {
    let rows = [
        row(ui, "State: " + state_name(info.state)),
        row(ui, "Time remaining: " + remaining_text(info)),
        row(ui, "Power: " + watts_text(info.power_draw_w) + " W")
    ];
    if info.health_pct != () {
        rows.push(row(ui, "Health: " + percent_text(info.health_pct)));
    }
    if info.devices.len() > 1 {
        for device in info.devices {
            rows.push(row(ui, device.name + ": " + percent_text(device.percentage) + " (" + state_name(device.state) + ")"));
        }
    }
    rows
}

fn render(monitor) {
    let info = battery;
    if info == () || !info.present {
        return ui.flex(#{ class: "container", children: [] });
    }

    let class = level_class(info, low, critical);
    let vertical = bar.orientation == "vertical";
    let children = [ui.text(#{ class: class, text: icon_for(info) })];
    if show_percentage && !vertical {
        children.push(ui.text(#{ class: class, text: percent_text(info.percentage) }));
    }

    let node = #{
        class: "container",
        on_click: ui.action.script_call("toggle_popup"),
        children: children
    };
    if vertical {
        node.tooltip = ui.flex(#{
            class: "tooltip",
            children: [ui.text(#{ text: percent_text(info.percentage) })]
        });
    }
    let key = get_monitor_key(monitor);
    if key in popup_monitors {
        node.popup = ui.popup(#{
            content: ui.flex(#{ class: "popup", children: popup_rows(ui, info) }),
            anchor: "bottom"
        });
    }
    ui.flex(node)
}
