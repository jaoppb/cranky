let player_map = #{};
let player_list = [];
let active_player = ();
// The bus name each monitor chose, by monitor key; a name that left the bus is ignored.
let selected = #{};
// The monitors (by key) showing the popup of the player they show.
let popup_monitors = #{};

fn init() {
}

fn metadata() {
    #{
        subscriptions: ["mpris"],
        styles: ["mpris"]
    }
}

fn refresh() {
    if "mpris" in signals && signals.mpris != () && "players" in signals.mpris {
        player_map = signals.mpris.players;
        active_player = ();
        if "active_player" in signals.mpris { active_player = signals.mpris.active_player; }
        player_list = player_map.keys();
        player_list.sort();
    } else {
        player_map = #{};
        player_list = [];
        active_player = ();
    }
}

// Rhai functions cannot see the globals of the script, so the callbacks and render() read them and
// pass them in.
fn monitor_key(mon) {
    if type_of(mon) == "string" {
        mon
    } else if type_of(mon) == "map" && "name" in mon {
        mon.name
    } else if type_of(mon) == "map" && "id" in mon {
        mon.id
    } else {
        ()
    }
}

// The bus name `key` shows: its own choice while that player is on the bus, else the player MPRIS
// reports as active, else the first by bus name; "" when nothing is on the bus.
fn resolve_bus_name(player_map, player_list, selected, active_player, key) {
    if player_list.len() == 0 { return ""; }
    if key != () && key in selected && selected[key] in player_map { return selected[key]; }
    if active_player != () && active_player in player_map { return active_player; }
    return player_list[0];
}

// The bus name `step` places after the one `key` shows, wrapping around the sorted list.
fn stepped_bus_name(player_map, player_list, selected, active_player, key, step) {
    let current = resolve_bus_name(player_map, player_list, selected, active_player, key);
    let idx = player_list.index_of(current);
    if idx < 0 { return ""; }
    let count = player_list.len();
    return player_list[(idx + step + count) % count];
}

// The playback position is polled only while some monitor shows the popup.
fn sync_position_watch(sys, popup_monitors) {
    sys.mpris.watch_position(popup_monitors.len() > 0);
}

// A Rhai function cannot see the globals of the script, so the map goes in and out by value.
fn toggled(popups, key) {
    if key in popups {
        popups.remove(key);
    } else {
        popups[key] = true;
    }
    popups
}

fn toggle_popup(ctx) {
    let key = monitor_key(ctx.monitor);
    if key == () { return; }
    popup_monitors = toggled(popup_monitors, key);
    sync_position_watch(sys, popup_monitors);
}

fn on_popup_dismiss(ctx) {
    let key = monitor_key(ctx.monitor);
    if key != () { popup_monitors.remove(key); }
    sync_position_watch(sys, popup_monitors);
}

// `node` as an element, with the popup of the player `bus_name` when `key` has it open.
fn with_popup(ui, popup_monitors, node, key, bus_name) {
    if key != () && key in popup_monitors {
        node.popup = ui.popup(#{
            content: ui.widget(#{
                name: "mpris_popup",
                class: "mpris_popup",
                instance_id: bus_name,
                options: #{ player: bus_name }
            }),
            anchor: "bottom"
        });
    }
    ui.flex(node)
}

fn cycle(player_map, player_list, selected, active_player, ctx, step) {
    let key = monitor_key(ctx.monitor);
    if key == () || player_list.len() <= 1 { return (); }
    return [key, stepped_bus_name(player_map, player_list, selected, active_player, key, step)];
}

// ScriptCall callbacks for player cycling
fn cycle_prev(ctx) {
    let chosen = cycle(player_map, player_list, selected, active_player, ctx, -1);
    if chosen != () { selected[chosen[0]] = chosen[1]; }
}

fn cycle_next(ctx) {
    let chosen = cycle(player_map, player_list, selected, active_player, ctx, 1);
    if chosen != () { selected[chosen[0]] = chosen[1]; }
}

fn get_player_display_name(player_map, bus) {
    let p = player_map[bus];
    if "name" in p {
        return p.name;
    }
    return bus;
}

fn neighbour_player_name(player_map, player_list, selected, active_player, key, step) {
    if player_list.len() <= 1 { return (); }
    let bus = stepped_bus_name(player_map, player_list, selected, active_player, key, step);
    return get_player_display_name(player_map, bus);
}

fn create_button(ui, icon, click_action, tooltip_text, class_name) {
    let ttip = ();
    if tooltip_text != () {
        ttip = ui.flex(#{
            class: "tooltip",
            children: [
                ui.text(#{ text: tooltip_text })
            ]
        });
    }

    return ui.flex(#{
        class: class_name,
        on_click: click_action,
        tooltip: ttip,
        children: [
            ui.text(#{ text: icon })
        ]
    });
}

fn render(monitor) {
    let key = monitor_key(monitor);
    let bus_name = resolve_bus_name(player_map, player_list, selected, active_player, key);
    if bus_name == "" {
        return ui.flex(#{ class: "container", children: [] });
    }

    let p = player_map[bus_name];

    let title = "Unknown";
    if "track_name" in p {
        if p.track_name != () {
            title = p.track_name;
        }
    }

    let artist = "";
    if "artist" in p {
        if p.artist != () {
            artist = p.artist;
        }
    }

    let is_playing = (p.status == "playing");

    let display_text = title;
    if artist != "" {
        display_text = artist + " — " + title;
    }

    let artist_disp = "Unknown";
    if artist != "" { artist_disp = artist; }

    let player_disp = bus_name;
    if "name" in p {
        if p.name != () { player_disp = p.name; }
    }

    let info_tooltip = ui.flex(#{
        class: "tooltip",
        children: [
            ui.text(#{ class: "title", text: "Title: " + title }),
            ui.text(#{ class: "artist", text: "Artist: " + artist_disp }),
            ui.text(#{ class: "status", text: "Status: " + p.status }),
            ui.text(#{ class: "player", text: "Player: " + player_disp })
        ]
    });

    // A vertical bar has no room for the track: one play/pause icon, the track in its tooltip; a
    // right click opens the popup
    if bar.orientation == "vertical" {
        let icon = "󰐊";
        if is_playing { icon = "󰏤"; }
        return with_popup(ui, popup_monitors, #{
            class: "container",
            children: [
                ui.flex(#{
                    class: "btn-play",
                    on_click: #{
                        left: ui.action.mpris.play_pause(bus_name),
                        right: ui.action.script_call("toggle_popup")
                    },
                    tooltip: info_tooltip,
                    children: [ ui.text(#{ text: icon }) ]
                })
            ]
        }, key, bus_name);
    }

    let children = [];

    // Player cycling: left arrow
    if player_list.len() > 1 {
        let prev_name = neighbour_player_name(player_map, player_list, selected, active_player, key, -1);
        children.push(create_button(ui, "󰅁", ui.action.script_call("cycle_prev"), prev_name, "btn-cycle"));
    }

    // Prev Track button
    children.push(create_button(ui, "󰒮", ui.action.mpris.previous(bus_name), "Previous Track", "btn-prev"));

    // Play/Pause button
    let status_icon = "󰐊";
    if is_playing { status_icon = "󰏤"; }
    let play_pause_ttip = "Play";
    if is_playing { play_pause_ttip = "Pause"; }
    children.push(create_button(ui, status_icon, ui.action.mpris.play_pause(bus_name), play_pause_ttip, "btn-play"));

    // Next Track button
    children.push(create_button(ui, "󰒭", ui.action.mpris.next(bus_name), "Next Track", "btn-next"));

    // Player cycling: right arrow
    if player_list.len() > 1 {
        let nxt = neighbour_player_name(player_map, player_list, selected, active_player, key, 1);
        children.push(create_button(ui, "󰅂", ui.action.script_call("cycle_next"), nxt, "btn-cycle"));
    }

    let max_width = 30;
    let truncated_text = display_text;
    if display_text.len() > max_width {
        truncated_text = display_text.sub_string(0, max_width - 3) + "...";
    }

    // Track info
    children.push(ui.flex(#{
        class: "track-info",
        on_click: ui.action.script_call("toggle_popup"),
        tooltip: info_tooltip,
        children: [
            ui.text(#{ text: truncated_text })
        ]
    }));

    return with_popup(ui, popup_monitors, #{
        class: "container",
        children: children,
    }, key, bus_name);
}
