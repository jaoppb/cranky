import "options" as options;
import "icons" as icons;
import "parts" as parts;

let device = "sink";
let step = 5;
let show_percentage = true;
let audio = #{};

// The scroll distance that makes one step, a notch of a mouse wheel, and what each monitor has
// scrolled towards the next one (positive is louder).
let notch = 15.0;
let scroll_sums = #{};

// A Rhai function called from another one cannot see the globals of the script, so what a helper
// needs is passed to it.
fn warn_option(sys, name, value, wanted, kept) {
    sys.log.warn(options::rejected("volume", name, value, wanted, kept));
}

fn is_number(value) {
    let kind = type_of(value);
    kind == "i64" || kind == "f64"
}

fn init() {
    let options = if "options" in config { config.options } else if "module" in config { config["module"] } else { config };
    if "device" in options {
        let target = options["device"];
        if type_of(target) == "string" && (target == "sink" || target == "source") {
            device = target;
        } else {
            warn_option(sys, "device", target, "\"sink\" or \"source\"", device);
        }
    }
    if "step" in options {
        let value = options["step"];
        if is_number(value) && value >= 1 && value <= 100 {
            step = value;
        } else {
            warn_option(sys, "step", value, "a number from 1 to 100", step);
        }
    }
    if "show_percentage" in options {
        let show = options["show_percentage"];
        if type_of(show) == "bool" {
            show_percentage = show;
        } else {
            warn_option(sys, "show_percentage", show, "true or false", show_percentage);
        }
    }
}

fn metadata() {
    #{
        subscriptions: ["audio"],
        styles: ["parts", "volume"]
    }
}

fn refresh() {
    audio = if "audio" in signals && signals.audio != () { signals.audio } else { #{} };
}

// Not `toggle_mute`: a script function of that name would take over `sys.audio.toggle_mute`.
fn toggle_device_mute(ctx) {
    sys.audio.toggle_mute(device);
}

fn step_up(ctx) {
    sys.audio.step_volume(device, step);
}

fn step_down(ctx) {
    sys.audio.step_volume(device, -step);
}

// Scrolling up, or to the right, is louder. The distance adds up per monitor, so a touchpad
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
        sys.audio.step_volume(device, step);
        sum -= notch;
    }
    while sum <= -notch {
        sys.audio.step_volume(device, -step);
        sum += notch;
    }
    scroll_sums[key] = sum;
}

// The second line of the tooltip: the level, or that the device is muted.
fn level_line(sys, info) {
    if info.muted {
        return sys.format.remark("muted.", "finally.");
    }
    let fact = info.volume.to_string() + "%.";
    if info.volume > 100 {
        return sys.format.remark(fact, "your ears, not mine.");
    }
    sys.format.remark(fact, "loud enough.")
}

fn tooltip_for(ui, sys, info) {
    ui.flex(#{
        class: "tooltip",
        children: [
            ui.text(#{ class: "title", text: info.description }),
            ui.text(#{ text: level_line(sys, info) })
        ]
    })
}

// The class of the icon plate: muted wins over a level over 100%.
fn plate_class(info) {
    if info.muted { "muted" } else if info.volume > 100 { "warning" } else { "" }
}

fn value_text(ui, info) {
    if info.muted {
        return ui.text(#{ class: "value muted", text: "off" });
    }
    ui.text(#{ class: "value", text: info.volume.to_string() })
}

fn render(monitor) {
    let info = if "available" in audio && audio.available && device in audio { audio[device] } else { () };
    if info == () {
        return ui.flex(#{ class: "container empty", children: [] });
    }

    let glyph = icons::volume(sys, device, info.muted, info.volume);
    let children = [parts::icon_plate(ui, plate_class(info), glyph, ())];
    if show_percentage {
        children.push(value_text(ui, info));
    }

    ui.flex(#{
        class: "container",
        on_click: #{ left: ui.action.script_call("toggle_device_mute") },
        on_scroll: ui.action.script_call("scrolled"),
        tooltip: tooltip_for(ui, sys, info),
        children: children
    })
}
