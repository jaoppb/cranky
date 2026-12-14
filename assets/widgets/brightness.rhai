let step = 5;
let show_percentage = true;
let brightness = #{};
let popup_monitors = #{};

// The scroll distance that makes one step, a notch of a mouse wheel, and what each monitor has
// scrolled towards the next one (positive is brighter).
let notch = 15.0;
let scroll_sums = #{};

fn init() {
    popup_monitors = #{};
    let options = if "options" in config { config.options } else if "module" in config { config["module"] } else { config };
    if "step" in options { step = options["step"]; }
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
    if "default" in popup_monitors {
        popup_monitors.remove("default");
    } else {
        popup_monitors["default"] = true;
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

fn refresh() {
    if "brightness" in signals {
        brightness = signals.brightness;
    }
}

fn step_up(mon) {
    sys.brightness.step(get_monitor_key(mon), step);
}

fn step_down(mon) {
    sys.brightness.step(get_monitor_key(mon), -step);
}

// Scrolling up, or to the right, is brighter. The distance adds up per monitor, so a touchpad
// steps once for every notch it covers, and turning back drops what was left over.
fn scrolled(mon, axis, amount) {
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

// `popup_up_1` and `popup_down_1` move the first monitor of the popup, and so on; the click of a
// script function carries no monitor, so each row has functions of its own. A Rhai function
// cannot be made in a loop, so the four rows are written out.
fn move_row(sys, brightness, index, delta) {
    let names = monitor_names(brightness);
    if index < names.len() {
        sys.brightness.step(names[index], delta);
    }
}

// The slider of a row sets its monitor to the value it was dragged or scrolled to.
fn set_row(sys, brightness, index, value) {
    let names = monitor_names(brightness);
    if index < names.len() {
        sys.brightness.set(names[index], value);
    }
}

fn popup_slider_1(monitor, value) { set_row(sys, brightness, 0, value); }
fn popup_slider_2(monitor, value) { set_row(sys, brightness, 1, value); }
fn popup_slider_3(monitor, value) { set_row(sys, brightness, 2, value); }
fn popup_slider_4(monitor, value) { set_row(sys, brightness, 3, value); }

fn popup_up_1() { move_row(sys, brightness, 0, step); }
fn popup_down_1() { move_row(sys, brightness, 0, -step); }
fn popup_up_2() { move_row(sys, brightness, 1, step); }
fn popup_down_2() { move_row(sys, brightness, 1, -step); }
fn popup_up_3() { move_row(sys, brightness, 2, step); }
fn popup_down_3() { move_row(sys, brightness, 2, -step); }
fn popup_up_4() { move_row(sys, brightness, 3, step); }
fn popup_down_4() { move_row(sys, brightness, 3, -step); }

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

fn popup_row(ui, index, name, percent) {
    let number = (index + 1).to_string();
    ui.flex(#{
        class: "row",
        children: [
            ui.text(#{ class: "name", text: name }),
            ui.text(#{ class: "button", text: "-", on_click: ui.action.script_call("popup_down_" + number) }),
            ui.slider(percent, #{
                class: "slider",
                min: 1,
                max: 100,
                step: 1,
                on_change: ui.action.script_call("popup_slider_" + number)
            }),
            ui.text(#{ class: "button", text: "+", on_click: ui.action.script_call("popup_up_" + number) }),
            ui.text(#{ class: "value", text: percent_text(percent) })
        ]
    })
}

fn build_popup(ui, brightness) {
    let rows = [];
    let names = monitor_names(brightness);
    for index in 0..names.len() {
        if index < 4 {
            rows.push(popup_row(ui, index, names[index], brightness[names[index]].percent));
        }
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
    if key in popup_monitors || "default" in popup_monitors {
        node.popup = build_popup(ui, brightness);
    }
    ui.flex(node)
}
