let format_str = "%H:%M";
let vertical_format_str = "%H\n%M";
let date_format_str = "%a %d %b";
let vertical_date_format_str = "%a\n%d";
let time_str = "";
let date_str = "";
let vertical_str = "";
let vertical_date_str = "";
let on_click_val = ();

fn init() {
    let options = if "options" in config { config.options } else if "module" in config { config["module"] } else { config };
    if "format" in options { format_str = options["format"]; }
    if "vertical_format" in options { vertical_format_str = options["vertical_format"]; }
    if "date_format" in options { date_format_str = options["date_format"]; }
    if "vertical_date_format" in options { vertical_date_format_str = options["vertical_date_format"]; }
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
    date_str = ascii_upper(sys.format.time(date_format_str));
    vertical_date_str = ascii_upper(sys.format.time(vertical_date_format_str));
}

// `text` with its ASCII letters in capitals, as Lua's `string.upper` writes them.
fn ascii_upper(text) {
    let capitals = "";
    for letter in text {
        capitals += if letter >= 'a' && letter <= 'z' { letter.to_upper() } else { letter };
    }
    capitals
}

// One text of class `role` per line of `text`, none for an empty `text`.
fn lines_of(ui, role, text) {
    let nodes = [];
    if text == "" { return nodes; }
    for line in text.split("\n") {
        nodes.push(ui.text(#{ class: role, text: line }));
    }
    nodes
}

fn render(monitor) {
    // The time, then the date: on one row, or one line under the other in a vertical bar. A
    // script function cannot see the globals, so they are passed to it.
    let children = [];
    if surface.orientation == "vertical" {
        children = lines_of(ui, "time", vertical_str) + lines_of(ui, "date", vertical_date_str);
    } else {
        children.push(ui.text(#{ class: "time", text: time_str }));
        if date_str != "" {
            children.push(ui.text(#{ class: "date", text: date_str }));
        }
    }
    let node = #{
        class: "root",
        children: children
    };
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
    ui.flex(node)
}
