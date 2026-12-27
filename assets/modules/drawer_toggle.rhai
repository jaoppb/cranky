// A button that shows and hides a drawer: a surface, most often one with `visible = false`. It is
// painted pressed while that surface shows on the button's output.
import "options" as options;

let target = "drawer";
// No `icon` draws the cog.
let icon = ();
// Whether `target` names a configured surface.
let known = false;
let surfaces = #{};

// The button holds one glyph.
fn first_character(text) {
    if text.len() > 0 { text.sub_string(0, 1) } else { "" }
}

// The option `name` when it is a string; otherwise `kept`, with a warning.
fn text_option(sys, options, name, kept) {
    if !(name in options) { return kept; }
    let value = options[name];
    if type_of(value) == "string" { return value; }
    let kept_as = if kept == () { "the cog" } else { kept };
    sys.log.warn(options::rejected("drawer_toggle", name, value, "a string", kept_as));
    kept
}

fn init() {
    let options = if "options" in config { config.options } else if "module" in config { config["module"] } else { config };
    // `bar` is the deprecated spelling of `surface`, which wins.
    let spelled_bar = text_option(sys, options, "bar", target);
    target = text_option(sys, options, "surface", spelled_bar);
    icon = text_option(sys, options, "icon", icon);
    known = "surfaces" in config && target in config.surfaces;
    if !known {
        sys.log.warn("drawer_toggle: no surface called " + target + " is configured");
    }
}

fn metadata() {
    #{
        subscriptions: ["surfaces"],
        styles: ["drawer_toggle"]
    }
}

fn refresh() {
    surfaces = if "surfaces" in signals && signals.surfaces != () { signals.surfaces } else { #{} };
}

fn render(monitor) {
    if !known {
        return ui.flex(#{ class: "root", children: [] });
    }
    let output = monitor.name;
    let pressed = target in surfaces && output in surfaces[target] && surfaces[target][output].visible;
    // The cog, dark on the accent colour while pressed, or the glyph of the `icon` option.
    let face = if icon == () {
        ui.image(#{ class: "cog", src: if pressed { "embedded:cog-pressed.svg" } else { "embedded:cog.svg" } })
    } else {
        ui.text(#{ class: if pressed { "glyph pressed" } else { "glyph" }, text: first_character(icon) })
    };
    ui.flex(#{
        class: if pressed { "toggle pressed" } else { "toggle" },
        on_click: #{ left: ui.action.surface("toggle", target) },
        children: [face]
    })
}
