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
    time_str = sys.time.format(format_str);
    vertical_str = sys.time.format(vertical_format_str);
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
    if key in popup_monitors {
        node.popup = ui.popup(#{
            // `module` is a reserved keyword in Rhai — `widget` is the alias.
            content: ui.widget("calendar", "calendar"),
            anchor: "bottom",
        });
    }
    if vertical { return ui.flex(node); }
    return ui.text(node);
}
