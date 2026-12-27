// The media card of one player, for a panel that embeds it with `ui.module`: a `NOW PLAYING` band
// over the cover, the track with its transport, and the progress. It picks the player itself and polls the position while its surface shows.
import "parts" as parts;

let player_map = #{};
let player_list = [];
let active_player = ();
// The bus name each monitor chose, by monitor id; a name that left the bus is ignored.
let selected = #{};

fn init() {
}

fn metadata() {
    #{
        subscriptions: ["mpris", "surfaces"],
        styles: ["card", "parts", "slider", "mpris_card"]
    }
}

// Whether the surface holding the card shows on some output; while the surfaces are unknown, whether
// there is a player.
fn watch_wanted(surfaces, name, players) {
    if surfaces == () || !(name in surfaces) { return players > 0; }
    let outputs = surfaces[name];
    for output in outputs.keys() {
        if outputs[output].visible { return true; }
    }
    false
}

fn refresh() {
    player_map = #{};
    active_player = ();
    if "mpris" in signals && signals.mpris != () && "players" in signals.mpris {
        player_map = signals.mpris.players;
        if "active_player" in signals.mpris { active_player = signals.mpris.active_player; }
    }
    player_list = player_map.keys();
    player_list.sort();
    let surfaces = if "surfaces" in signals { signals.surfaces } else { () };
    sys.mpris.watch_position(watch_wanted(surfaces, surface.name, player_list.len()));
}

// Rhai functions cannot see the globals of the script, so the callbacks and render() read them and
// pass them in.
// The bus name `key` shows: its own choice while that player is on the bus, else the player MPRIS
// reports as active, else the first by bus name; "" when nothing is on the bus.
fn resolve_bus_name(player_map, player_list, selected, active_player, key) {
    if player_list.len() == 0 { return ""; }
    if key != () && key in selected && selected[key] in player_map { return selected[key]; }
    if active_player != () && active_player in player_map { return active_player; }
    player_list[0]
}

// The bus name `step` places after `current` in the sorted list, wrapping around.
fn stepped_bus_name(player_list, current, step) {
    let count = player_list.len();
    player_list[(player_list.index_of(current) + step + count) % count]
}

fn cycle_prev(ctx) {
    let key = ctx.monitor;
    if key == () || player_list.len() == 0 { return; }
    let current = resolve_bus_name(player_map, player_list, selected, active_player, key);
    selected[key] = stepped_bus_name(player_list, current, -1);
}

fn cycle_next(ctx) {
    let key = ctx.monitor;
    if key == () || player_list.len() == 0 { return; }
    let current = resolve_bus_name(player_map, player_list, selected, active_player, key);
    selected[key] = stepped_bus_name(player_list, current, 1);
}

// The slider sets the position on release and on a scroll, not while it is dragged.
fn seek_to(ctx, bus_name) {
    if ctx.phase != "drag" {
        sys.mpris.set_position(bus_name, ctx.value);
    }
}

// The value of `name` in the player `p`, or () when it has none.
fn field(p, name) {
    if name in p { p[name] } else { () }
}

fn or_else(value, fallback) {
    if value == () { fallback } else { value }
}

// `seconds` as m:ss, or h:mm:ss from an hour on; `0:00` when there are none.
fn format_time(sys, seconds) {
    let total = if seconds == () { 0 } else { seconds.to_int() };
    if total < 0 { total = 0; }
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let rest = total % 60;
    if hours > 0 {
        return hours.to_string() + ":" + sys.format.pad(minutes, 2) + ":" + sys.format.pad(rest, 2);
    }
    minutes.to_string() + ":" + sys.format.pad(rest, 2)
}

fn line(ui, sys, class, text) {
    ui.text(#{ class: class, text: sys.format.truncate(text, 30) })
}

// The cover, or a music glyph in its place while there is no picture to show.
fn cover(ui, art) {
    let placeholder = ui.flex(#{
        class: "cover placeholder",
        children: [ui.text(#{ class: "glyph", text: "󰎇" })]
    });
    if art == () {
        return placeholder;
    }
    ui.image(#{ class: "cover", src: art, fallback: placeholder })
}

// A button around `icon` that does `action`, inert unless `enabled`; `look` is one more class.
fn button(ui, icon, action, enabled, look) {
    let class = if look == "" { "button" } else { "button " + look };
    let node = #{
        class: if enabled { class } else { class + " disabled" },
        children: [ui.text(#{ class: "glyph", text: icon })]
    };
    if enabled {
        node.on_click = #{ left: action };
    }
    ui.flex(node)
}

fn transport_row(ui, p, bus_name, players) {
    let icon = if field(p, "status") == "playing" { "󰏤" } else { "󰐊" };
    let children = [
        button(ui, "󰒮", ui.action.mpris.previous(bus_name), field(p, "can_go_previous") == true, ""),
        button(ui, icon, ui.action.mpris.play_pause(bus_name), true, "primary"),
        button(ui, "󰒭", ui.action.mpris.next(bus_name), field(p, "can_go_next") == true, "")
    ];
    if players > 1 {
        children.insert(0, button(ui, "󰅁", ui.action.script_call("cycle_prev"), true, "cycle"));
        children.push(button(ui, "󰅂", ui.action.script_call("cycle_next"), true, "cycle"));
    }
    ui.flex(#{ class: "transport", children: children })
}

fn track_row(ui, sys, p, controls) {
    let names = ui.flex(#{
        class: "names",
        children: [
            line(ui, sys, "title", or_else(field(p, "track_name"), "unknown track")),
            line(ui, sys, "artist", or_else(field(p, "artist"), "unknown artist"))
        ]
    });
    let info = ui.flex(#{ class: "info", children: [names, controls] });
    ui.flex(#{ class: "track", children: [cover(ui, field(p, "art_url")), info] })
}

// The elapsed time, then the slider and the length when the player can seek in the track.
fn progress_row(ui, sys, p, bus_name) {
    let position = field(p, "position");
    let length = field(p, "length");
    let children = [ui.text(#{ class: "time", text: format_time(sys, position) })];
    if field(p, "can_seek") == true && length != () && length > 0.0 {
        let value = or_else(position, 0.0);
        if value > length { value = length; }
        children.push(ui.slider(value, #{
            class: "slider",
            min: 0,
            max: length,
            step: 1,
            on_change: ui.action.script_call("seek_to", bus_name)
        }));
        children.push(ui.text(#{ class: "time", text: format_time(sys, length) }));
    }
    ui.flex(#{ class: "seek", children: children })
}

fn render(monitor) {
    let bus_name = resolve_bus_name(player_map, player_list, selected, active_player, monitor.id);
    if bus_name == "" {
        return ui.flex(#{ class: "root", children: [] });
    }
    let p = player_map[bus_name];
    let controls = transport_row(ui, p, bus_name, player_list.len());
    let name = line(ui, sys, "player", or_else(field(p, "name"), bus_name));
    let body = ui.flex(#{
        class: "body",
        children: [track_row(ui, sys, p, controls), progress_row(ui, sys, p, bus_name)]
    });
    ui.flex(#{ class: "root card banded", children: [parts::band(ui, "NOW PLAYING", [name]), body] })
}
