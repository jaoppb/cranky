// The popup of the mpris module: one instance per player, with the seek and volume controls of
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
        styles: ["parts", "slider", "mpris_popup"]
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

// A button around `glyph`, inert when `action` is `()`; `look` is one more class.
fn button(ui, glyph, action, look) {
    let class_name = if look == "" { "button" } else { "button " + look };
    let node = #{
        class: if action == () { class_name + " disabled" } else { class_name },
        children: [ui.text(#{ class: "glyph", text: glyph })]
    };
    if action != () { node.on_click = #{ left: action }; }
    ui.flex(node)
}

fn slider_class(enabled) {
    if enabled { "slider" } else { "slider disabled" }
}

fn or_else(value, fallback) {
    if value == () { fallback } else { value }
}

// The title with the player's name at its right end, and the artist under them.
fn names(ui, p, player) {
    let heading = ui.flex(#{
        class: "heading",
        children: [
            ui.text(#{ class: "title", text: or_else(field(p, "track_name"), "unknown track") }),
            ui.text(#{ class: "player", text: or_else(field(p, "name"), player) })
        ]
    });
    let artist = ui.text(#{ class: "artist", text: or_else(field(p, "artist"), "unknown artist") });
    ui.flex(#{ class: "names", children: [heading, artist] })
}

fn transport_row(ui, p, player) {
    let glyph = if field(p, "status") == "playing" { "󰏤" } else { "󰐊" };
    let back = if field(p, "can_go_previous") == true { ui.action.mpris.previous(player) } else { () };
    let forward = if field(p, "can_go_next") == true { ui.action.mpris.next(player) } else { () };
    ui.flex(#{
        class: "transport",
        children: [
            button(ui, "󰒮", back, ""),
            button(ui, glyph, ui.action.mpris.play_pause(player), "primary"),
            button(ui, "󰒭", forward, "")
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

// The cover left of the track's lines and its transport.
fn track_row(ui, p, player) {
    let info = ui.flex(#{ class: "info", children: [names(ui, p, player), transport_row(ui, p, player)] });
    ui.flex(#{ class: "track", children: [cover(ui, field(p, "art_url")), info] })
}

fn seek_row(ui, sys, p, player) {
    let length = field(p, "length");
    let position = or_else(field(p, "position"), 0.0);
    let enabled = field(p, "can_seek") == true && length != () && length > 0.0;
    let max = if enabled { length } else { 1.0 };
    if position > max { position = max; }
    let slider = #{ class: slider_class(enabled), min: 0, max: max, step: 1 };
    let back = ();
    let forward = ();
    if enabled {
        slider.on_change = ui.action.script_call("seek_to");
        back = ui.action.mpris.seek(player, -10);
        forward = ui.action.mpris.seek(player, 10);
    }
    ui.flex(#{
        class: "row",
        children: [
            button(ui, "-10s", back, "text"),
            ui.text(#{ class: "time", text: format_time(sys, field(p, "position"), "0:00") }),
            ui.slider(position, slider),
            ui.text(#{ class: "time", text: format_time(sys, length, "--:--") }),
            button(ui, "+10s", forward, "text")
        ]
    })
}

fn volume_row(ui, p, player) {
    let volume = field(p, "volume");
    let enabled = field(p, "can_control") == true && volume != ();
    let percent = if enabled { (volume * 100.0 + 0.5).floor().to_int() } else { 0 };
    let slider = #{ class: slider_class(enabled), min: 0, max: 100, step: 1 };
    let down = ();
    let up = ();
    if enabled {
        slider.on_change = ui.action.script_call("volume_to");
        down = ui.action.mpris.step_volume(player, -0.05);
        up = ui.action.mpris.step_volume(player, 0.05);
    }
    ui.flex(#{
        class: "row",
        children: [
            button(ui, "-", down, "step"),
            ui.slider(percent, slider),
            button(ui, "+", up, "step"),
            ui.text(#{ class: if enabled { "value" } else { "value off" }, text: if enabled { percent.to_string() } else { "off" } })
        ]
    })
}

fn render(monitor) {
    if state == () {
        return ui.flex(#{ class: "root frame", children: [] });
    }
    ui.flex(#{
        class: "root frame",
        children: [
            track_row(ui, state, player),
            seek_row(ui, sys, state, player),
            volume_row(ui, state, player)
        ]
    })
}
