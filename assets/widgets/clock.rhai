let format_str = "%H:%M:%S";
let vertical_format_str = "%H\n%M";
let time_str = "";
let vertical_str = "";
let on_click_val = ();
let popup_monitors = #{};

fn init() {
    popup_monitors = #{};
    let options = if "options" in config { config.options } else if "module" in config { config["module"] } else { config };
    if "format" in options { format_str = options["format"]; }
    if "vertical_format" in options { vertical_format_str = options["vertical_format"]; }
    if "on_click" in options {
        on_click_val = ui.action.exec(options["on_click"]);
    } else {
        on_click_val = ui.action.script_call("toggle_popup");
    }
}

fn metadata() {
    #{
        subscriptions: ["time"],
        styles: ["clock"]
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

fn toggle_popup(mon) {
    let key = get_monitor_key(mon);
    if key in popup_monitors {
        popup_monitors.remove(key);
    } else {
        popup_monitors[key] = true;
    }
}

fn toggle_popup() {
    let key = "default";
    if key in popup_monitors {
        popup_monitors.remove(key);
    } else {
        popup_monitors[key] = true;
    }
}

fn on_popup_dismiss(mon) {
    if mon == () || mon == "default" {
        popup_monitors = #{};
    } else {
        let key = get_monitor_key(mon);
        if key in popup_monitors {
            popup_monitors.remove(key);
        }
    }
}

fn on_popup_dismiss() {
    popup_monitors = #{};
}

fn pad(value, width) {
    let text = value.to_string();
    while text.len() < width { text = "0" + text; }
    text
}

fn expand(pattern, time) {
    let yr = pad(time.year, 4);
    let mo = pad(time.month, 2);
    let da = pad(time.day, 2);
    let h_24 = pad(time.hour, 2);
    let m = pad(time.minute, 2);
    let s = pad(time.second, 2);

    let p = "AM";
    let h_12 = time.hour;
    if time.hour >= 12 { p = "PM"; }
    if h_12 > 12 { h_12 = h_12 - 12; }
    if h_12 == 0 { h_12 = 12; }
    let h_12_str = pad(h_12, 2);

    let result = pattern;
    result.replace("%Y", yr);
    result.replace("%m", mo);
    result.replace("%d", da);
    result.replace("%H", h_24);
    result.replace("%M", m);
    result.replace("%S", s);
    result.replace("%I", h_12_str);
    result.replace("%p", p);
    result.replace("%R", `${h_24}:${m}`);
    result.replace("%T", `${h_24}:${m}:${s}`);
    result
}

fn refresh() {
    if "time" in signals && type_of(signals.time) == "map" {
        time_str = expand(format_str, signals.time);
        vertical_str = expand(vertical_format_str, signals.time);
    }
}

fn render(monitor) {
    let node = #{
        class: "time",
        text: time_str
    };
    let vertical = bar.orientation == "vertical";
    if vertical {
        node.remove("text");
        // A script function cannot see the globals, so the lines are built here.
        node.children = [];
        for line in vertical_str.split("\n") {
            node.children.push(ui.text(#{ text: line }));
        }
    }
    if on_click_val != () {
        node.on_click = on_click_val;
    }
    let key = get_monitor_key(monitor);
    if key in popup_monitors || "default" in popup_monitors {
        node.popup = ui.popup(#{
            // `module` is a reserved keyword in Rhai — `widget` is the alias.
            content: ui.widget("calendar", "calendar"),
            anchor: "bottom",
        });
    }
    if vertical { return ui.flex(node); }
    return ui.text(node);
}
