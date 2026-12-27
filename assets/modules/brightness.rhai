import "options" as options;
import "icons" as icons;
import "parts" as parts;

let step = 5;
let show_percentage = true;
let brightness = #{};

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
    let options = if "options" in config { config.options } else if "module" in config { config["module"] } else { config };
    if "step" in options {
        let value = options["step"];
        if is_number(value) && value > 0 && value <= 100 {
            step = value;
        } else {
            sys.log.warn(options::rejected("brightness", "step", value, "a number above 0 and at most 100", step));
        }
    }
    if "show_percentage" in options { show_percentage = options["show_percentage"]; }
}

fn metadata() {
    #{
        subscriptions: ["brightness"],
        styles: ["parts", "slider", "brightness"]
    }
}

fn toggle_popup(ctx) {
    sys.popup.toggle(ctx.monitor);
}

fn refresh() {
    brightness = if "brightness" in signals && signals.brightness != () { signals.brightness } else { #{} };
}

fn step_up(ctx) {
    sys.brightness.step(ctx.monitor, step);
}

fn step_down(ctx) {
    sys.brightness.step(ctx.monitor, -step);
}

// Scrolling up, or to the right, is brighter. The distance adds up per monitor, so a touchpad
// steps once for every notch it covers, and turning back drops what was left over.
fn scrolled(ctx) {
    let key = ctx.monitor;
    let axis = ctx.axis;
    let amount = ctx.amount;
    if axis != "vertical" && axis != "horizontal" { return; }
    let delta = if axis == "vertical" { -amount } else { amount };
    let sum = if key in scroll_sums { scroll_sums[key] } else { 0.0 };
    if sum * delta < 0.0 { sum = 0.0; }
    sum += delta;
    while sum >= notch {
        step_up!(ctx);
        sum -= notch;
    }
    while sum <= -notch {
        step_down!(ctx);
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

// A button of a popup row, calling `action` for the monitor `name`.
fn popup_button(ui, glyph, action, name) {
    ui.flex(#{
        class: "button",
        on_click: ui.action.script_call(action, name),
        children: [ui.text(glyph)]
    })
}

// The cells of one monitor's row: its name, `-`, its slider, `+` and its level.
fn popup_cells(ui, name, percent) {
    [
        ui.text(#{ class: "label name", text: name }),
        popup_button(ui, "-", "popup_down", name),
        ui.slider(percent, #{
            class: "slider",
            min: 1,
            max: 100,
            step: 1,
            on_change: ui.action.script_call("popup_slider", name)
        }),
        popup_button(ui, "+", "popup_up", name),
        ui.text(#{ class: "value", text: percent.to_string() })
    ]
}

// One grid of every row, so that the columns stay aligned however long a name is.
fn build_popup(ui, brightness) {
    let cells = [];
    for name in monitor_names(brightness) {
        cells += popup_cells(ui, name, brightness[name].percent);
    }
    ui.popup(#{
        content: ui.grid(#{ class: "popup frame", children: cells }),
        anchor: "bottom"
    })
}

fn render(monitor) {
    let key = monitor.id;
    if !(key in brightness) {
        return ui.flex(#{ class: "container empty", children: [] });
    }
    let info = brightness[key];

    let children = [parts::icon_plate(ui, "", icons::brightness(sys, info.percent), ())];
    if show_percentage {
        children.push(ui.text(#{ class: "value", text: info.percent.to_string() }));
    }

    let node = #{
        class: "container",
        on_click: #{ left: ui.action.script_call("toggle_popup") },
        on_scroll: ui.action.script_call("scrolled"),
        children: children
    };
    if surface.orientation == "vertical" {
        let line = sys.format.remark("brightness " + info.percent.to_string() + "%.", "squint less.");
        node.tooltip = ui.flex(#{ class: "tooltip", children: [ui.text(#{ text: line })] });
    }
    if sys.popup.is_open(monitor) {
        node.popup = build_popup(ui, brightness);
    }
    ui.flex(node)
}
