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
    sys.log.warn("volume: option " + name + " = " + value.to_string() + " is not " + wanted + "; keeping " + kept.to_string());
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
        styles: ["volume"]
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

// The muted icon of each device, and the ones for the quiet, the middle and the loud third of
// the range; a microphone has one icon at any level.
fn icon_for(device, info) {
    if info.muted {
        return if device == "source" { "󰍭" } else { "󰖁" };
    }
    if device == "source" { return "󰍬"; }
    let level_icons = ["󰕿", "󰖀", "󰕾"];
    let volume = if info.volume > 100 { 100 } else { info.volume };
    let index = volume * 3 / 100;
    if index > 2 { index = 2; }
    level_icons[index]
}

fn percent_text(value) {
    value.to_string() + "%"
}

fn class_of(class, info) {
    if info.muted { class + " muted" } else { class }
}

fn step_button(ui, text, action) {
    ui.text(#{ class: "button", text: text, on_click: #{ left: ui.action.script_call(action) } })
}

fn tooltip_for(ui, info) {
    ui.flex(#{
        class: "tooltip",
        children: [
            ui.text(#{ text: info.description }),
            ui.text(#{ text: percent_text(info.volume) })
        ]
    })
}

fn render(monitor) {
    let info = if "available" in audio && audio.available && device in audio { audio[device] } else { () };
    if info == () {
        return ui.flex(#{ class: "container", children: [] });
    }

    let children = [ui.text(#{ class: class_of("icon", info), text: icon_for(device, info) })];
    // A vertical bar is too narrow for the percentage and the `-` and `+` areas.
    if bar.orientation != "vertical" {
        if show_percentage {
            children.push(ui.text(#{ class: class_of("label", info), text: percent_text(info.volume) }));
        }
        children.insert(0, step_button(ui, "-", "step_down"));
        children.push(step_button(ui, "+", "step_up"));
    }

    ui.flex(#{
        class: "container",
        on_click: #{ left: ui.action.script_call("toggle_device_mute") },
        on_scroll: ui.action.script_call("scrolled"),
        tooltip: tooltip_for(ui, info),
        children: children
    })
}
