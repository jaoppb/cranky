// The button of the top bar that opens and closes the drawer. It shows itself pressed while the
// drawer is shown, which it learns from the `bars` signal.

fn init() {}

fn metadata() {
    #{ subscriptions: ["surfaces"], styles: ["drawer"] }
}

fn refresh() {}

fn render(monitor) {
    // Rhai functions cannot see globals such as `signals`: read them here, in render.
    let pressed = "surfaces" in signals && "drawer" in signals.surfaces
        && monitor.name in signals.surfaces.drawer && signals.surfaces.drawer[monitor.name].visible;
    ui.flex(#{
        class: if pressed { "toggle pressed" } else { "toggle" },
        on_click: ui.action.surface("toggle", "drawer"),
        children: [ui.text(#{ text: "󰒓" })],
    })
}
