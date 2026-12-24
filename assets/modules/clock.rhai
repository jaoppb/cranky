let format_str = "%H:%M:%S";
let vertical_format_str = "%H\n%M";
let time_str = "";
let vertical_str = "";
let on_click_val = ();

fn init() {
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

fn toggle_popup(ctx) {
    sys.popup.toggle(ctx.monitor);
}

fn refresh() {
    time_str = sys.format.time(format_str);
    vertical_str = sys.format.time(vertical_format_str);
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
    if sys.popup.is_open(monitor) {
        node.popup = ui.popup(#{
            // `module` is a reserved keyword in Rhai, so scripts call `load_module`.
            content: ui.load_module("calendar", "calendar"),
            anchor: "bottom",
        });
    }
    if vertical { return ui.flex(node); }
    return ui.text(node);
}
