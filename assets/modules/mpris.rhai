let player_map = #{};
let player_list = [];
let active_player = ();
// The bus name each monitor chose, by monitor id; a name that left the bus is ignored.
let selected = #{};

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

fn toggle_popup(ctx) {
    sys.popup.toggle(ctx.monitor);
    sys.mpris.watch_position(sys.popup.any_open());
}

// The popup is already closed by the time this runs; the playback position is polled only while
// some monitor shows it.
fn on_popup_dismiss(ctx) {
    sys.mpris.watch_position(sys.popup.any_open());
}

// `node` as an element, with the popup of the player `bus_name` when `is_open`.
fn with_popup(ui, is_open, node, bus_name) {
    if is_open {
        node.popup = ui.popup(#{
            content: ui.load_module(#{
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
    let key = ctx.monitor;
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

// What the tooltip says of the player `player` in `status`; only a pause gets a remark.
fn status_line(sys, status, player) {
    let fact = status + " on " + player + ".";
    if status == "paused" {
        return sys.format.remark(fact, "good.");
    }
    fact
}

// The tooltip of the track: its title, its artist and where it plays. An empty `title` is one the
// player did not give.
fn track_tooltip(ui, sys, title, artist, status_text) {
    let shown = if title == "" { sys.format.remark("unknown track", "it did not say.") } else { title };
    let by = if artist == "" { "unknown artist" } else { artist };
    ui.flex(#{
        class: "tooltip",
        children: [
            ui.text(#{ class: "title", text: shown }),
            ui.text(#{ class: "artist", text: by }),
            ui.text(#{ class: "status", text: status_text })
        ]
    })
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
    let key = monitor.id;
    let is_open = sys.popup.is_open(monitor);
    let bus_name = resolve_bus_name(player_map, player_list, selected, active_player, key);
    if bus_name == "" {
        return ui.flex(#{ class: "container", children: [] });
    }

    let p = player_map[bus_name];

    let title = "";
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

    let shown_title = if title == "" { "unknown track" } else { title };
    let display_text = shown_title;
    if artist != "" {
        display_text = artist + " — " + shown_title;
    }

    let player_disp = bus_name;
    if "name" in p {
        if p.name != () { player_disp = p.name; }
    }

    let status_text = status_line(sys, p.status, player_disp);
    let info_tooltip = track_tooltip(ui, sys, title, artist, status_text);

    // A vertical bar has no room for the track: one play/pause icon, the track in its tooltip; a
    // right click opens the popup
    if surface.orientation == "vertical" {
        let icon = "󰐊";
        if is_playing { icon = "󰏤"; }
        return with_popup(ui, is_open, #{
            class: "container",
            children: [
                ui.flex(#{
                    class: "button primary",
                    on_click: #{
                        left: ui.action.mpris.play_pause(bus_name),
                        right: ui.action.script_call("toggle_popup")
                    },
                    tooltip: info_tooltip,
                    children: [ ui.text(#{ text: icon }) ]
                })
            ]
        }, bus_name);
    }

    let children = [];

    // Player cycling: left arrow
    if player_list.len() > 1 {
        let prev_name = neighbour_player_name(player_map, player_list, selected, active_player, key, -1);
        children.push(create_button(ui, "󰅁", ui.action.script_call("cycle_prev"), prev_name, "button cycle"));
    }

    // Prev Track button
    children.push(create_button(ui, "󰒮", ui.action.mpris.previous(bus_name), sys.format.remark("previous track.", "again."), "button"));

    // Play/Pause button
    let status_icon = "󰐊";
    if is_playing { status_icon = "󰏤"; }
    let play_pause_ttip = if is_playing {
        sys.format.remark("pause.", "good.")
    } else {
        sys.format.remark("play.", "go on.")
    };
    children.push(create_button(ui, status_icon, ui.action.mpris.play_pause(bus_name), play_pause_ttip, "button primary"));

    // Next Track button
    children.push(create_button(ui, "󰒭", ui.action.mpris.next(bus_name), sys.format.remark("next track.", "this one too?"), "button"));

    // Player cycling: right arrow
    if player_list.len() > 1 {
        let nxt = neighbour_player_name(player_map, player_list, selected, active_player, key, 1);
        children.push(create_button(ui, "󰅂", ui.action.script_call("cycle_next"), nxt, "button cycle"));
    }

    let max_width = 30;
    let truncated_text = sys.format.truncate(display_text, max_width);

    // Track info
    children.push(ui.flex(#{
        class: if is_playing { "track-info" } else { "track-info paused" },
        on_click: ui.action.script_call("toggle_popup"),
        tooltip: info_tooltip,
        children: [
            ui.text(#{ text: truncated_text })
        ]
    }));

    return with_popup(ui, is_open, #{
        class: "container",
        children: children,
    }, bus_name);
}
