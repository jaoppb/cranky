// The newest toasts of the notifications, critical ones first: the root of a surface of its own,
// which it shows while there is a toast and hides when the last one goes. A left click runs the
// default action of a toast, or dismisses one without; a right click dismisses.
import "entry" as entry;
import "when" as when;
import "options" as option_text;

// Set by `init`: the limit and the time rules.
let settings = ();
let now = 0;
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
    settings = entry::settings("notification_toasts", options);
    for warning in settings.warnings {
        sys.log.warn(warning);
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
        subscriptions: ["notifications", "surfaces", "hyprland", "time"],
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
    now = if "time" in signals && signals.time != () { signals.time.unix } else { 0 };
    let state = if "notifications" in signals { signals.notifications } else { () };
    let entries = toasts_of(state);
    let current = keys_of(entries);
    let arrived = has_new(current, seen);
    seen = current;
    let drawn = if entries.len() < settings.limit { entries.len() } else { settings.limit };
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

fn toast(ui, sys, item, time) {
    let dismiss = ui.action.notifications("dismiss", item.id);
    let runs = entry::default_action(item) != ();
    let left = if runs { ui.action.notifications("invoke", item.id) } else { dismiss };
    ui.flex(#{
        class: "toast card banded " + item.urgency + if runs { " actionable" } else { "" },
        key: item.id.to_string(),
        on_click: #{ left: left, right: dismiss },
        children: [entry::band(ui, sys, item, time, []), entry::content(ui, sys, item)]
    })
}

fn render(monitor) {
    let children = [];
    for item in toasts {
        children.push(toast(ui, sys, item, when::label(sys, settings.rules, item.time, now)));
    }
    if waiting > 0 {
        children.push(ui.flex(#{ class: "more", key: "more", children: [ui.text("+" + waiting + " more")] }));
    }
    ui.flex(#{ class: "root", children: children })
}
