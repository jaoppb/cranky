// The newest toasts of the notifications, critical ones first: the root of a surface of its own,
// which it shows while there is a toast and hides when the last one goes. A click dismisses.
import "parts" as parts;
import "options" as option_text;

let limit = 5;
let follow = "arrival";
// The toasts drawn, and how many more wait for a place.
let toasts = [];
let waiting = 0;
// The toasts of the last refresh, to tell an arrival from a dismissal.
let seen = #{};
// Whether the surface was last asked to show, and the output focused then.
let showing = false;
let home = ();

fn init() {
    let options = if "options" in config { config.options } else if "module" in config { config["module"] } else { config };
    if "limit" in options {
        let wanted = options["limit"];
        if (type_of(wanted) == "i64" || type_of(wanted) == "f64") && wanted >= 1 && wanted % 1 == 0 {
            limit = wanted.to_int();
        } else {
            sys.log.warn(option_text::rejected("notification_toasts", "limit", wanted, "a whole number from 1", limit));
        }
    }
    if "follow" in options {
        let wanted = options["follow"];
        // What `follow` takes: when the stack moves to the focused monitor.
        if wanted == "arrival" || wanted == "stay" || wanted == "focus" {
            follow = wanted;
        } else {
            sys.log.warn(option_text::rejected("notification_toasts", "follow", wanted, "\"arrival\", \"stay\" or \"focus\"", follow));
        }
    }
}

fn metadata() {
    #{
        // Hyprland is what says which monitor is focused.
        subscriptions: ["notifications", "surfaces", "hyprland"],
        styles: ["card", "parts", "notification_toasts"]
    }
}

// The entries that show as toasts, critical ones first and each group newest first. Do not
// disturb leaves only the critical ones.
fn toasts_of(state) {
    if state == () || !("items" in state) { return []; }
    let critical = [];
    let others = [];
    for item in state.items {
        if item.toast && item.urgency == "critical" {
            critical.push(item);
        } else if item.toast && !state.dnd {
            others.push(item);
        }
    }
    critical + others
}

// What tells the toasts of `entries` apart from their replacements and repeats.
fn keys_of(entries) {
    let keys = #{};
    for item in entries {
        keys[item.id.to_string() + ":" + item.time + ":" + item.count] = true;
    }
    keys
}

// Whether `current` holds a key that `before` does not.
fn has_new(current, before) {
    for key in current.keys() {
        if !(key in before) { return true; }
    }
    false
}

fn visible_somewhere(surfaces, name) {
    if surfaces == () || !(name in surfaces) { return false; }
    let outputs = surfaces[name];
    for output in outputs.keys() {
        if outputs[output].visible { return true; }
    }
    false
}

fn hide(sys, name) {
    sys.surface("hide", name, #{ monitor: "all" });
}

fn refresh() {
    let state = if "notifications" in signals { signals.notifications } else { () };
    let entries = toasts_of(state);
    let current = keys_of(entries);
    let arrived = has_new(current, seen);
    seen = current;
    let drawn = if entries.len() < limit { entries.len() } else { limit };
    toasts = entries.extract(0, drawn);
    waiting = entries.len() - drawn;

    // Show, move or hide the surface.
    let surfaces = if "surfaces" in signals { signals.surfaces } else { () };
    let visible = visible_somewhere(surfaces, surface.name);
    if entries.len() == 0 {
        if showing || visible { hide(sys, surface.name); }
        showing = false;
        return;
    }
    let monitor = sys.monitors.focused();
    let focused = if monitor == () { () } else { monitor.name };
    let moves = follow == "focus" || (follow == "arrival" && arrived);
    let moved = focused != () && focused != home;
    // A surface someone hid by hand stays hidden until the next arrival.
    if !showing || (arrived && !visible) || (visible && moves && moved) {
        // On the focused output only, or on every output while none is focused.
        if visible { hide(sys, surface.name); }
        sys.surface("show", surface.name);
        showing = true;
        home = focused;
    }
}

// The hour and minute of `unix` seconds, in the zone written `zone` as `+hhmm`.
fn clock(sys, zone, unix) {
    let offset = 0;
    if zone.len() >= 5 {
        offset = (parse_int(zone.sub_string(1, 2)) * 60 + parse_int(zone.sub_string(3, 2))) * 60;
        if zone.starts_with("-") { offset = -offset; }
    }
    let of_day = ((unix.to_int() + offset) % 86400 + 86400) % 86400;
    sys.format.pad(of_day / 3600, 2) + ":" + sys.format.pad(of_day % 3600 / 60, 2)
}

// `text` with its ASCII letters in capitals, as Lua's `string.upper` writes them.
fn ascii_upper(text) {
    let capitals = "";
    for letter in text {
        capitals += if letter >= 'a' && letter <= 'z' { letter.to_upper() } else { letter };
    }
    capitals
}

fn band(ui, sys, item) {
    let app = if item.app != "" { item.app } else { "notification" };
    let title = ascii_upper(sys.format.truncate(app, 28));
    if item.urgency == "critical" {
        title = "! URGENT · " + title;
    }
    let trailing = [ui.text(#{ class: "time", text: clock(sys, sys.format.time("%z"), item.time) })];
    if item.count > 1 {
        trailing.insert(0, ui.text(#{ class: "count", text: "x" + item.count }));
    }
    parts::band(ui, title, trailing)
}

fn content(ui, item) {
    let children = [ui.text(#{ class: "summary", text: item.summary })];
    if item.body != "" {
        children.push(ui.text(#{ class: "message", text: item.body }));
    }
    if "value" in item && item.value != () {
        children.push(ui.progress(#{ value: item.value / 100.0 }));
    }
    ui.flex(#{ class: "body", children: children })
}

fn toast(ui, sys, item) {
    let dismiss = ui.action.notifications("dismiss", item.id);
    ui.flex(#{
        class: "toast card banded " + item.urgency,
        key: item.id.to_string(),
        on_click: #{ left: dismiss, right: dismiss },
        children: [band(ui, sys, item), content(ui, item)]
    })
}

fn render(monitor) {
    let children = [];
    for item in toasts {
        children.push(toast(ui, sys, item));
    }
    if waiting > 0 {
        children.push(ui.flex(#{ class: "more", children: [ui.text("+" + waiting + " more")] }));
    }
    ui.flex(#{ class: "root", children: children })
}
