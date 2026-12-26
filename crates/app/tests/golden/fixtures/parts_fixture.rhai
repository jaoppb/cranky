// Every shared part of the built-in modules once, drawn by the golden tests. The Lua fixture
// draws the same tree.
import "parts" as parts;
import "sliders" as sliders;

fn metadata() {
    #{ styles: ["card", "parts", "slider", "parts_fixture"] }
}

fn ignored(ctx) {}

fn line(ui, children) {
    ui.flex(#{ class: "line", children: children })
}

fn text(ui, class, value) {
    ui.text(#{ class: class, text: value })
}

fn button(ui, class) {
    ui.flex(#{ class: class, children: [ui.text("󰒭")] })
}

fn word(ui, value) {
    ui.flex(#{ class: "button text", children: [ui.text(value)] })
}

fn progress(ui, class, value) {
    ui.progress(#{ class: class, value: value })
}

fn row(ui, state, value) {
    let control = sliders::control(ui, 45, 0, ui.action.script_call("ignored"), state);
    let icon = parts::icon_plate(ui, state, "󰕾", ());
    sliders::row(ui, "VOLUME", icon, control, text(ui, "value", value))
}

fn render(monitor) {
    let labels = [
        text(ui, "label", "CPU"),
        text(ui, "label warning", "CPU"),
        text(ui, "label critical", "CPU"),
        text(ui, "label bone", "DP-1"),
    ];
    let plates = [
        parts::icon_plate(ui, "", "󰕾", ()),
        parts::icon_plate(ui, "muted", "󰖁", ()),
        parts::icon_plate(ui, "ok", "󰂄", ()),
        parts::icon_plate(ui, "warning", "󰁻", ()),
        parts::icon_plate(ui, "critical", "󰁺", ()),
    ];
    let buttons = [button(ui, "button"), button(ui, "button primary"), button(ui, "button disabled"), word(ui, "today")];
    let band = parts::band(ui, "SYSTEM", [text(ui, "chip", "today")]);
    let frame = ui.flex(#{
        class: "frame",
        children: [
            line(ui, labels),
            line(ui, plates),
            line(ui, buttons),
            parts::card(ui, band, [ui.text("card content")]),
            row(ui, "", "45"),
            row(ui, "muted", "off"),
            progress(ui, "", 0.45),
            progress(ui, "warning", 0.65),
            progress(ui, "critical", 0.9),
        ]
    });
    // A root is `:focus` with its monitor, so the frame is not the root.
    ui.flex(#{ class: "page", children: [frame, text(ui, "module-error", "clock.lua, line 12.")] })
}
