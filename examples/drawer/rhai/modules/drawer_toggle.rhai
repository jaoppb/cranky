// The button of the top bar that opens and closes the drawer. It shows itself pressed while the
// drawer is shown, which it learns from the `bars` signal.

fn init() {}

fn metadata() {
    #{ subscriptions: ["bars"], styles: ["drawer"] }
}

fn refresh() {}

fn render(monitor) {
    // Rhai functions cannot see globals such as `signals`: read them here, in render.
    let pressed = "bars" in signals && "drawer" in signals.bars
        && monitor.name in signals.bars.drawer && signals.bars.drawer[monitor.name].visible;
    ui.flex(#{
        class: if pressed { "toggle pressed" } else { "toggle" },
        on_click: ui.action.bar("toggle", "drawer"),
        children: [ui.text(#{ text: "󰒓" })],
    })
}
