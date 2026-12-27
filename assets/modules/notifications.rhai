// The bar item of the notifications: a bell, how many were not seen, and do not disturb. A left
// click opens the list in a popup; a right click toggles do not disturb. While the popup is open
// everything counts as seen.
import "parts" as parts;
import "icons" as icons;

let state = #{ available: false };

fn metadata() {
    #{
        subscriptions: ["notifications"],
        styles: ["parts", "notifications"]
    }
}

fn see(sys, unread) {
    if sys.popup.any_open() && unread > 0 {
        sys.notifications.mark_read();
    }
}

fn refresh() {
    state = if "notifications" in signals && signals.notifications != () { signals.notifications } else { #{ available: false } };
    see(sys, if "unread" in state { state.unread } else { 0 });
}

fn toggle_popup(ctx) {
    sys.popup.toggle(ctx.monitor);
    see(sys, if "unread" in state { state.unread } else { 0 });
}

// What the tooltip says: do not disturb first, then what was not seen.
fn tooltip_line(sys, state) {
    let line = state.unread.to_string() + " unread.";
    if state.urgent > 0 {
        let urgent = if state.urgent == 1 { "one" } else { state.urgent.to_string() };
        line += " " + urgent + " urgent.";
    }
    if state.dnd {
        return if state.unread > 0 { "do not disturb. " + line } else { "do not disturb." };
    }
    if state.unread == 0 {
        return sys.format.remark("nothing unread.", "good.");
    }
    line
}

fn render(monitor) {
    if !state.available {
        return ui.flex(#{ class: "container empty", children: [] });
    }
    let plate = if state.dnd { "muted" } else { "" };
    let children = [parts::icon_plate(ui, plate, icons::notifications(state.dnd), ())];
    if state.unread > 0 {
        let mark = if state.urgent > 0 { "!" } else { "" };
        children.push(ui.text(#{ class: "value", text: mark + state.unread }));
    }
    let node = #{
        class: "container",
        on_click: #{ left: ui.action.script_call("toggle_popup"), right: ui.action.notifications("toggle_dnd") },
        tooltip: ui.flex(#{ class: "tooltip", children: [ui.text(#{ text: tooltip_line(sys, state) })] }),
        children: children
    };
    if sys.popup.is_open(monitor) {
        let list = ui.load_module(#{ class: "list", name: "notifications_list", instance_id: "popup", options: #{ host: "popup" } });
        node.popup = ui.popup(#{ content: ui.flex(#{ class: "popup frame", children: [list] }), anchor: "bottom" });
    }
    ui.flex(node)
}
