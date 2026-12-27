// The quick-actions panel, the root of a drawer: a column of the sections the `sections`
// option lists. A section whose source is missing (no player, no audio output, no backlight on
// this output, Cranky not receiving notifications) is left out of the tree.
import "icons" as icons;
import "sliders" as sliders;
import "parts" as parts;
import "options" as option_text;

let sections = ["calendar", "media", "volume", "brightness", "system", "notifications"];
let players = #{};
let audio = ();
let brightness = #{};
let notifications = #{ available: false };
// The entries the notifications section shows: fewer than the list's own, the panel being tall.
let notifications_limit = 3;

fn warn(sys, message) {
    sys.log.warn("quick_actions: " + message);
}

// The known names of `value`, each once, in order; `defaults` when it is not a list.
fn parse_sections(sys, value, defaults) {
    if type_of(value) != "array" {
        warn(sys, "option sections is not a list; showing the default sections");
        return defaults;
    }
    let parsed = [];
    for name in value {
        if type_of(name) != "string" || !(name in defaults) {
            warn(sys, "skipping the unknown section " + name.to_string());
        } else if name in parsed {
            warn(sys, "skipping the repeated section " + name);
        } else {
            parsed.push(name);
        }
    }
    parsed
}

// `value` when it is a whole number from 1, else `kept`.
fn parse_limit(sys, value, kept) {
    if (type_of(value) == "i64" || type_of(value) == "f64") && value >= 1 && value % 1 == 0 {
        return value.to_int();
    }
    let expected = "a whole number from 1";
    sys.log.warn(option_text::rejected("quick_actions", "notifications_limit", value, expected, kept));
    kept
}

fn init() {
    let options = if "options" in config { config.options } else if "module" in config { config["module"] } else { config };
    if "sections" in options {
        sections = parse_sections(sys, options["sections"], sections);
    }
    if "notifications_limit" in options {
        notifications_limit = parse_limit(sys, options["notifications_limit"], notifications_limit);
    }
}

// The signal each section that can hide needs; the others show always.
fn metadata() {
    let section_signals = #{ media: "mpris", volume: "audio", brightness: "brightness", notifications: "notifications" };
    let subscriptions = [];
    for name in sections {
        if name in section_signals { subscriptions.push(section_signals[name]); }
    }
    #{
        subscriptions: subscriptions,
        styles: ["card", "parts", "slider", "quick_actions"]
    }
}

fn refresh() {
    players = if "mpris" in signals && signals.mpris != () && "players" in signals.mpris { signals.mpris.players } else { #{} };
    audio = if "audio" in signals { signals.audio } else { () };
    brightness = if "brightness" in signals && signals.brightness != () { signals.brightness } else { #{} };
    notifications = if "notifications" in signals && signals.notifications != () { signals.notifications } else { #{ available: false } };
}

// Not named after the `sys.audio` calls: a script function of the same name and arity would
// take their place.
fn mute_clicked(ctx) {
    sys.audio.toggle_mute("sink");
}

fn volume_changed(ctx) {
    sys.audio.set_volume("sink", ctx.value);
}

fn brightness_changed(ctx, output) {
    sys.brightness.set(output, ctx.value);
}

// The embeds are named, so their call options hold whatever the surface configures for these modules.
fn embed(ui, name, options) {
    ui.load_module(#{ class: "embed", name: name, instance_id: "quick_actions", options: options })
}

fn card(ui, class, children) {
    ui.flex(#{ class: class, children: children })
}

fn media_section(ui, players) {
    if players.len() == 0 { return (); }
    card(ui, "section", [embed(ui, "mpris_card", #{})])
}

// An icon plate, a slider and, in the band over them, the value.
fn volume_section(ui, sys, audio) {
    if audio == () || !audio.available || audio.sink == () { return (); }
    let sink = audio.sink;
    let state = if sink.muted { "muted" } else { "" };
    let thumb = if sink.volume > 100 { 100 } else { sink.volume };
    let glyph = icons::volume(sys, "sink", sink.muted, sink.volume);
    sliders::row(
        ui,
        "VOLUME",
        parts::icon_plate(ui, state, glyph, ui.action.script_call("mute_clicked")),
        sliders::control(ui, thumb, 0, ui.action.script_call("volume_changed"), state),
        ui.text(#{ class: "value", text: if sink.muted { "off" } else { sink.volume.to_string() } })
    )
}

fn brightness_section(ui, sys, brightness, output) {
    if !(output in brightness) { return (); }
    let percent = brightness[output].percent;
    sliders::row(
        ui,
        "BRIGHTNESS",
        parts::icon_plate(ui, "", icons::brightness(sys, percent), ()),
        sliders::control(ui, percent, 1, ui.action.script_call("brightness_changed", output)),
        ui.text(#{ class: "value", text: percent.to_string() })
    )
}

// No card around it: the list draws its own band and cards, as in the popup of `notifications`.
fn notifications_section(ui, notifications, limit) {
    if !notifications.available { return (); }
    embed(ui, "notifications_list", #{ limit: limit })
}

fn render(monitor) {
    let children = [];
    for name in sections {
        let section = switch name {
            "media" => media_section(ui, players),
            "volume" => volume_section(ui, sys, audio),
            "brightness" => brightness_section(ui, sys, brightness, monitor.id),
            "system" => card(ui, "section", [embed(ui, "metrics_card", #{})]),
            "calendar" => card(ui, "section", [embed(ui, "calendar", #{ size: "full" })]),
            "notifications" => notifications_section(ui, notifications, notifications_limit),
            _ => (),
        };
        if section != () { children.push(section); }
    }
    ui.flex(#{ class: "root frame", children: children })
}
