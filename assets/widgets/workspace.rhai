let workspaces = [];
let active_workspaces = #{};
let focused_monitor = "";

fn init() {}

fn metadata() {
    #{
        subscriptions: ["hyprland"],
        styles: ["workspace"]
    }
}

// A special workspace is a negative number on older Hyprland, and a name (a string) on 0.57.
fn has_special(id) {
    let kind = type_of(id);
    kind == "string" || ((kind == "i64" || kind == "i32") && id != 0)
}

// Regular workspaces first, then numbered specials, then specials known only by name.
fn order_rank(id) {
    if type_of(id) == "string" { return 2; }
    if id > 0 { 0 } else { 1 }
}

// Replaces every character outside [A-Za-z0-9_-] with a dash, as the Lua widget does.
fn id_safe(text) {
    let safe = "";
    for ch in text.chars() {
        let keep = (ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') || (ch >= '0' && ch <= '9') || ch == '_' || ch == '-';
        safe += if keep { ch.to_string() } else { "-" };
    }
    safe
}

fn refresh() {
    if !("hyprland" in signals) || signals.hyprland == () { return; }
    let hypr = signals.hyprland;
    
    workspaces = hypr.workspaces;
    if "focused_monitor" in hypr && hypr.focused_monitor != () {
        focused_monitor = hypr.focused_monitor;
    } else {
        focused_monitor = "";
    }
    
    active_workspaces.clear();
    for m in hypr.monitors {
        let state = #{};
        state.active = m.active_workspace_id;
        if has_special(m.special_workspace_id) {
            state.special = m.special_workspace_id;
        }
        active_workspaces[m.name] = state;
        
        let found = false;
        for ws in workspaces {
            if ws.id == m.active_workspace_id {
                found = true;
                break;
            }
        }
        if !found {
            let empty_ws = #{};
            empty_ws.id = m.active_workspace_id;
            empty_ws.name = m.active_workspace_id.to_string();
            empty_ws.monitor = m.name;
            workspaces.push(empty_ws);
        }

        if "special" in state {
            let found_sp = false;
            for ws in workspaces {
                if ws.id == state.special {
                    found_sp = true;
                    break;
                }
            }
            if !found_sp {
                let empty_ws = #{};
                empty_ws.id = state.special;
                empty_ws.name = "special";
                empty_ws.monitor = m.name;
                workspaces.push(empty_ws);
            }
        }
    }
    
    workspaces.sort(|a, b| {
        let rank_a = order_rank(a.id);
        let rank_b = order_rank(b.id);
        if rank_a != rank_b {
            return if rank_a < rank_b { -1 } else { 1 };
        }
        if a.id == b.id { return 0; }
        // Numbered specials count down from -1, the others count up.
        let a_first = if rank_a == 1 { a.id > b.id } else { a.id < b.id };
        if a_first { -1 } else { 1 }
    });
}

fn render(monitor) {
    let monitor_id = monitor.id;
    let active_id = -1;
    let special_id = -1;
    if monitor_id in active_workspaces {
        let state = active_workspaces[monitor_id];
        if "active" in state { active_id = state.active; }
        if "special" in state { special_id = state.special; }
    }
    
    let is_monitor_focused = (focused_monitor == monitor_id);
    
    let children = [];
    
    for ws in workspaces {
        if ws.monitor == monitor_id {
            let label = ws.name;
            let is_special = false;
            if label.starts_with("special:") {
                label = label.sub_string(8);
                is_special = true;
            } else if type_of(ws.id) == "string" || ws.id < 0 {
                is_special = true;
            }
            if is_special && (label == "" || label == ws.id.to_string()) { label = "special"; }
            let current_active = if has_special(special_id) && special_id != -1 { special_id } else { active_id };
            let is_visible = (ws.id == current_active);
            
            let on_click_cmd = if is_special {
                ui.action.exec("hyprctl dispatch 'hl.dsp.workspace.toggle_special(\"" + label + "\")'")
            } else {
                ui.action.exec("hyprctl dispatch 'hl.dsp.focus({ workspace = \"" + ws.id.to_string() + "\"})'")
            };
            
            // A narrow bar shows only the first character of a special workspace's name.
            let shown = label;
            if is_special && bar.orientation == "vertical" && label.len() > 0 {
                shown = label.sub_string(0, 1);
            }
            let text_node = ui.text(#{
                class: "label",
                text: shown
            });
            
            let tooltip_node = ui.flex(#{
                class: "tooltip",
                children: [
                    ui.text(#{ text: "Switch to workspace " + label })
                ]
            });
            
            let classes = "item";
            if is_visible {
                if is_monitor_focused {
                    classes = "item active focused";
                } else {
                    classes = "item active";
                }
            }

            // A special workspace's name has a colon, which an element id cannot hold.
            let item_id = "ws-" + id_safe(ws.id.to_string());

            let box_node = ui.flex(#{
                class: classes,
                id: item_id,
                key: item_id,
                children: [text_node],
                on_click: on_click_cmd,
                tooltip: tooltip_node
            });
            
            children.push(box_node);
        }
    }
    
    ui.flex(#{
        class: "container",
        children: children
    })
}
