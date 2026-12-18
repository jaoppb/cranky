let step = 5;
let show_percentage = true;
let brightness = #{};
let popup_monitors = #{};

// The scroll distance that makes one step, a notch of a mouse wheel, and what each monitor has
// scrolled towards the next one (positive is brighter).
let notch = 15.0;
let scroll_sums = #{};

// Whether `value` is an integer or a float (a NaN passes, and fails every comparison after).
fn is_number(value) {
    let kind = type_of(value);
    kind == "i64" || kind == "f64"
}

fn init() {
    popup_monitors = #{};
    let options = if "options" in config { config.options } else if "module" in config { config["module"] } else { config };
    if "step" in options {
        let value = options["step"];
        if is_number(value) && value > 0 && value <= 100 {
            step = value;
        } else {
            sys.log.warn("brightness: option step = " + value.to_string() + " is not a number above 0 and at most 100; keeping " + step.to_string());
        }
    }
    if "show_percentage" in options { show_percentage = options["show_percentage"]; }
}

fn metadata() {
    #{
        subscriptions: ["brightness"],
        styles: ["brightness"]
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
    brightness = if "brightness" in signals && signals.brightness != () { signals.brightness } else { #{} };
}

fn step_up(ctx) {
    let mon = ctx.monitor;
    sys.brightness.step(get_monitor_key(mon), step);
}

fn step_down(ctx) {
    let mon = ctx.monitor;
    sys.brightness.step(get_monitor_key(mon), -step);
}

// Scrolling up, or to the right, is brighter. The distance adds up per monitor, so a touchpad
// steps once for every notch it covers, and turning back drops what was left over.
fn scrolled(ctx) {
    let mon = ctx.monitor;
    let axis = ctx.axis;
    let amount = ctx.amount;
    if axis != "vertical" && axis != "horizontal" { return; }
    let key = get_monitor_key(mon);
    let delta = if axis == "vertical" { -amount } else { amount };
    let sum = if key in scroll_sums { scroll_sums[key] } else { 0.0 };
    if sum * delta < 0.0 { sum = 0.0; }
    sum += delta;
    while sum >= notch {
        sys.brightness.step(key, step);
        sum -= notch;
    }
    while sum <= -notch {
        sys.brightness.step(key, -step);
        sum += notch;
    }
    scroll_sums[key] = sum;
}

// The names of the monitors that have a backlight, in order. A Rhai function called from another
// one cannot see the globals of the script, so what a helper needs is passed to it.
fn monitor_names(brightness) {
    let names = brightness.keys();
    names.sort();
    names
}

// The buttons and the slider of a popup row are bound to the name of the row's monitor, which
// the functions get after the context.
fn popup_up(ctx, name) {
    sys.brightness.step(name, step);
}

fn popup_down(ctx, name) {
    sys.brightness.step(name, -step);
}

// The slider of a row sets its monitor to the value it was dragged or scrolled to.
fn popup_slider(ctx, name) {
    sys.brightness.set(name, ctx.value);
}

// One icon for the dim, the middle and the bright third of the range.
fn icon_for(info) {
    let level_icons = ["󰃞", "󰃟", "󰃠"];
    let index = info.percent * 3 / 100;
    if index > 2 { index = 2; }
    level_icons[index]
}

fn percent_text(value) {
    value.to_string() + "%"
}

fn popup_row(ui, name, percent) {
    ui.flex(#{
        class: "row",
        children: [
            ui.text(#{ class: "name", text: name }),
            ui.text(#{ class: "button", text: "-", on_click: ui.action.script_call("popup_down", name) }),
            ui.slider(percent, #{
                class: "slider",
                min: 1,
                max: 100,
                step: 1,
                on_change: ui.action.script_call("popup_slider", name)
            }),
            ui.text(#{ class: "button", text: "+", on_click: ui.action.script_call("popup_up", name) }),
            ui.text(#{ class: "value", text: percent_text(percent) })
        ]
    })
}

fn build_popup(ui, brightness) {
    let rows = [];
    let names = monitor_names(brightness);
    for name in names {
        rows.push(popup_row(ui, name, brightness[name].percent));
    }
    ui.popup(#{
        content: ui.flex(#{ class: "popup", children: rows }),
        anchor: "bottom"
    })
}

fn render(monitor) {
    let key = get_monitor_key(monitor);
    if !(key in brightness) {
        return ui.flex(#{ class: "container", children: [] });
    }
    let info = brightness[key];

    let vertical = bar.orientation == "vertical";
    let children = [ui.text(#{ class: "icon", text: icon_for(info) })];
    if show_percentage && !vertical {
        children.push(ui.text(#{ class: "label", text: percent_text(info.percent) }));
    }

    // A horizontal bar has `-` and `+` areas around the item; a vertical one is too narrow.
    if !vertical {
        children.insert(0, ui.text(#{ class: "button", text: "-", on_click: #{ left: ui.action.script_call("step_down") } }));
        children.push(ui.text(#{ class: "button", text: "+", on_click: #{ left: ui.action.script_call("step_up") } }));
    }

    let node = #{
        class: "container",
        on_click: #{ left: ui.action.script_call("toggle_popup") },
        on_scroll: ui.action.script_call("scrolled"),
        children: children
    };
    if vertical {
        node.tooltip = ui.flex(#{
            class: "tooltip",
            children: [ui.text(#{ text: percent_text(info.percent) })]
        });
    }
    if key in popup_monitors {
        node.popup = build_popup(ui, brightness);
    }
    ui.flex(node)
}
