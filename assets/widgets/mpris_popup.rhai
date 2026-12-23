// The popup of the mpris widget: one instance per player, with the seek and volume controls of
// the player it is given in `options.player`.
let player = ();
let state = ();

fn init() {
    let options = if "options" in config { config.options } else if "module" in config { config["module"] } else { config };
    if "player" in options { player = options.player; }
}

fn metadata() {
    #{
        subscriptions: ["mpris"],
        styles: ["mpris_popup"]
    }
}

fn refresh() {
    state = ();
    if "mpris" in signals && signals.mpris != () && "players" in signals.mpris && player != () {
        if player in signals.mpris.players { state = signals.mpris.players[player]; }
    }
}

// The slider of the seek row sets the position to where it was dragged or scrolled to.
fn seek_to(ctx) {
    sys.mpris.set_position(player, ctx.value);
}

// The slider of the volume row sets the volume, from 0 to 100, as a fraction.
fn volume_to(ctx) {
    sys.mpris.set_volume(player, ctx.value / 100.0);
}

// The value of `name` in the player `p`, or () when it has none.
fn field(p, name) {
    if name in p { p[name] } else { () }
}

// `seconds` as m:ss, or h:mm:ss from an hour on; `missing` when there are none.
fn format_time(sys, seconds, missing) {
    if seconds == () { return missing; }
    let total = seconds.to_int();
    if total < 0 { total = 0; }
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let rest = total % 60;
    if hours > 0 {
        return hours.to_string() + ":" + sys.format.pad(minutes, 2) + ":" + sys.format.pad(rest, 2);
    }
    minutes.to_string() + ":" + sys.format.pad(rest, 2)
}

fn button(ui, text, action) {
    let node = #{ class: "button", text: text };
    if action != () { node.on_click = action; }
    ui.text(node)
}

fn row_class(enabled) {
    if enabled { "row" } else { "row disabled" }
}

fn or_else(value, fallback) {
    if value == () { fallback } else { value }
}

fn info_row(ui, p, player) {
    ui.flex(#{
        class: "info",
        children: [
            ui.text(#{ class: "title", text: or_else(field(p, "track_name"), "Unknown") }),
            ui.text(#{ class: "artist", text: or_else(field(p, "artist"), "Unknown") }),
            ui.text(#{ class: "player", text: or_else(field(p, "name"), player) })
        ]
    })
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

// The cover left of the track's lines.
fn track_row(ui, p, player) {
    let children = [cover(ui, field(p, "art_url")), info_row(ui, p, player)];
    ui.flex(#{ class: "track", children: children })
}

fn seek_row(ui, sys, p, player) {
    let length = field(p, "length");
    let position = or_else(field(p, "position"), 0.0);
    let enabled = field(p, "can_seek") == true && length != () && length > 0.0;
    let max = if enabled { length } else { 1.0 };
    if position > max { position = max; }
    let slider = #{ class: "slider", min: 0, max: max, step: 1 };
    let back = ();
    let forward = ();
    if enabled {
        slider.on_change = ui.action.script_call("seek_to");
        back = ui.action.mpris.seek(player, -10);
        forward = ui.action.mpris.seek(player, 10);
    }
    ui.flex(#{
        class: row_class(enabled),
        children: [
            button(ui, "-10s", back),
            ui.text(#{ class: "time", text: format_time(sys, field(p, "position"), "0:00") }),
            ui.slider(position, slider),
            ui.text(#{ class: "time", text: format_time(sys, length, "--:--") }),
            button(ui, "+10s", forward)
        ]
    })
}

fn transport_row(ui, player) {
    ui.flex(#{
        class: "row",
        children: [
            button(ui, "󰒮", ui.action.mpris.previous(player)),
            button(ui, "󰐊/󰏤", ui.action.mpris.play_pause(player)),
            button(ui, "󰒭", ui.action.mpris.next(player))
        ]
    })
}

fn volume_row(ui, p, player) {
    let volume = field(p, "volume");
    let enabled = field(p, "can_control") == true && volume != ();
    let percent = if enabled { (volume * 100.0 + 0.5).floor().to_int() } else { 0 };
    let slider = #{ class: "slider", min: 0, max: 100, step: 1 };
    let down = ();
    let up = ();
    if enabled {
        slider.on_change = ui.action.script_call("volume_to");
        down = ui.action.mpris.step_volume(player, -0.05);
        up = ui.action.mpris.step_volume(player, 0.05);
    }
    ui.flex(#{
        class: row_class(enabled),
        children: [
            button(ui, "-", down),
            ui.slider(percent, slider),
            button(ui, "+", up),
            ui.text(#{ class: "value", text: percent.to_string() + "%" })
        ]
    })
}

fn render(monitor) {
    if state == () {
        return ui.flex(#{ class: "root", children: [] });
    }
    ui.flex(#{
        class: "root",
        children: [
            track_row(ui, state, player),
            seek_row(ui, sys, state, player),
            transport_row(ui, player),
            volume_row(ui, state, player)
        ]
    })
}
