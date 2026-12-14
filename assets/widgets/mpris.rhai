let player_map = #{};
let player_list = [];
let active_idx = 0;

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
        player_list = player_map.keys();
        player_list.sort();

        // Clamp active_idx to valid range
        if active_idx >= player_list.len() { active_idx = player_list.len() - 1; }
        if active_idx < 0 { active_idx = 0; }
    } else {
        player_map = #{};
        player_list = [];
        active_idx = 0;
    }
}

// ScriptCall callbacks for player cycling
fn cycle_prev(ctx) {
    if player_list.len() <= 1 { return; }
    active_idx = active_idx - 1;
    if active_idx < 0 { active_idx = player_list.len() - 1; }
}

fn cycle_next(ctx) {
    if player_list.len() <= 1 { return; }
    active_idx = active_idx + 1;
    if active_idx >= player_list.len() { active_idx = 0; }
}

// Rhai functions cannot see the globals of the script, so render() reads them and passes them in.
fn get_active_player(player_map, player_list, active_idx) {
    if player_list.len() == 0 { return [(), ""]; }
    let bus_name = player_list[active_idx];
    return [player_map[bus_name], bus_name];
}

fn get_player_display_name(player_map, player_list, idx) {
    let bus = player_list[idx];
    let p = player_map[bus];
    if "name" in p {
        return p.name;
    }
    return bus;
}

fn prev_player_name(player_map, player_list, active_idx) {
    if player_list.len() <= 1 { return (); }
    let idx = active_idx - 1;
    if idx < 0 { idx = player_list.len() - 1; }
    return get_player_display_name(player_map, player_list, idx);
}

fn next_player_name(player_map, player_list, active_idx) {
    if player_list.len() <= 1 { return (); }
    let idx = active_idx + 1;
    if idx >= player_list.len() { idx = 0; }
    return get_player_display_name(player_map, player_list, idx);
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
    let p_res = get_active_player(player_map, player_list, active_idx);
    if p_res[0] == () {
        return ui.flex(#{ class: "container", children: [] });
    }
    
    let p = p_res[0];
    let bus_name = p_res[1];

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

    // A vertical bar has no room for the track: one play/pause icon, the track in its tooltip
    if bar.orientation == "vertical" {
        let icon = "󰐊";
        if is_playing { icon = "󰏤"; }
        return ui.flex(#{
            class: "container",
            children: [
                ui.flex(#{
                    class: "btn-play",
                    on_click: ui.action.exec("playerctl --player=" + bus_name + " play-pause"),
                    tooltip: info_tooltip,
                    children: [ ui.text(#{ text: icon }) ]
                })
            ]
        });
    }

    let children = [];

    // Player cycling: left arrow
    if player_list.len() > 1 {
        let prev_name = prev_player_name(player_map, player_list, active_idx);
        children.push(create_button(ui, "󰅁", ui.action.script_call("cycle_prev"), prev_name, "btn-cycle"));
    }

    // Prev Track button
    children.push(create_button(ui, "󰒮", ui.action.exec("playerctl --player=" + bus_name + " previous"), "Previous Track", "btn-prev"));

    // Play/Pause button
    let status_icon = "󰐊";
    if is_playing { status_icon = "󰏤"; }
    let play_pause_ttip = "Play";
    if is_playing { play_pause_ttip = "Pause"; }
    children.push(create_button(ui, status_icon, ui.action.exec("playerctl --player=" + bus_name + " play-pause"), play_pause_ttip, "btn-play"));

    // Next Track button
    children.push(create_button(ui, "󰒭", ui.action.exec("playerctl --player=" + bus_name + " next"), "Next Track", "btn-next"));

    // Player cycling: right arrow
    if player_list.len() > 1 {
        let nxt = next_player_name(player_map, player_list, active_idx);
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
        tooltip: info_tooltip,
        children: [
            ui.text(#{ text: truncated_text })
        ]
    }));

    return ui.flex(#{
        class: "container",
        children: children,
    });
}
