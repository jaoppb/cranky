// The list of notifications, the newest first, with do not disturb and clear-all above it: a
// module of its own, so that a popup and a drawer can both embed it. What it shows on a surface
// counts as seen; in the popup of `notifications` that module sees to it.
import "entry" as entry;
import "when" as when;
import "parts" as parts;

// Set by `init`: the limit and the time rules.
let settings = ();
let host = "";
let state = #{ available: false };
let now = 0;

fn init() {
    let options = if "options" in config { config.options } else if "module" in config { config["module"] } else { config };
    if "host" in options { host = options["host"]; }
    settings = entry::settings("notifications_list", options);
    for warning in settings.warnings {
        sys.log.warn(warning);
    }
}

fn metadata() {
    let subscriptions = ["notifications", "time"];
    if host != "popup" {
        subscriptions.push("surfaces");
    }
    #{ subscriptions: subscriptions, styles: ["card", "parts", "notifications_list"] }
}

fn on_screen(surfaces, host, name) {
    if host == "popup" || surfaces == () || !(name in surfaces) { return false; }
    let outputs = surfaces[name];
    for output in outputs.keys() {
        if outputs[output].visible { return true; }
    }
    false
}

fn refresh() {
    state = if "notifications" in signals && signals.notifications != () { signals.notifications } else { #{ available: false } };
    now = if "time" in signals && signals.time != () { signals.time.unix } else { 0 };
    let surfaces = if "surfaces" in signals { signals.surfaces } else { () };
    if "unread" in state && state.unread > 0 && on_screen(surfaces, host, surface.name) {
        sys.notifications.mark_read();
    }
}

fn header(ui, state) {
    let dnd = ui.text(#{
        class: if state.dnd { "chip on" } else { "chip" },
        text: if state.dnd { "DND ON" } else { "DND" },
        on_click: #{ left: ui.action.notifications("toggle_dnd") }
    });
    let clear = #{ class: if state.items.is_empty() { "chip off" } else { "chip" }, text: "CLEAR" };
    if !state.items.is_empty() {
        clear.on_click = #{ left: ui.action.notifications("clear") };
    }
    parts::band(ui, "NOTIFICATIONS", [dnd, ui.text(clear)])
}

fn card(ui, sys, item, time) {
    let dismiss = ui.action.notifications("dismiss", item.id);
    let close = ui.text(#{ class: "chip close", text: "󰅖", on_click: #{ left: dismiss } });
    let clicks = #{ right: dismiss };
    let hover = "";
    if entry::default_action(item) != () {
        clicks.left = ui.action.notifications("invoke", item.id);
        hover = " actionable";
    }
    ui.flex(#{
        class: "entry " + item.urgency + hover,
        key: item.id.to_string(),
        on_click: clicks,
        children: [entry::band(ui, sys, item, time, [close]), entry::content(ui, sys, item)]
    })
}

// A row of one line under the entries, keyed like them; an entry's key is a number, never a class.
fn line(ui, class, text) {
    ui.flex(#{ class: class, key: class, children: [ui.text(text)] })
}

fn render(monitor) {
    if !state.available {
        return ui.flex(#{ class: "root empty", children: [] });
    }
    let rows = [];
    let count = state.items.len();
    let shown = if count < settings.limit { count } else { settings.limit };
    for index in 0..shown {
        let item = state.items[index];
        rows.push(card(ui, sys, item, when::label(sys, settings.rules, item.time, now)));
    }
    if count == 0 {
        rows.push(line(ui, "nothing", sys.format.remark("no notifications.", "good.")));
    } else if count > settings.limit {
        rows.push(line(ui, "more", "+" + (count - settings.limit) + " more"));
    }
    ui.flex(#{ class: "root", children: [header(ui, state), ui.flex(#{ class: "rows", children: rows })] })
}
