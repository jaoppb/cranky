// The drawer's content: a title, a few buttons that run a command, and one that closes the drawer.

fn init() {}

fn metadata() {
    #{ subscriptions: [], styles: ["drawer"] }
}

fn refresh() {}

fn render(monitor) {
    // `ui` is a global too, so the nodes are built in render.
    let entries = [
        ["Mute", "wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle"],
        ["Volume up", "wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%+"],
        ["Volume down", "wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%-"],
        ["Lock", "loginctl lock-session"],
    ];
    let children = [ui.text(#{ text: "Quick settings", class: "title" })];
    for entry in entries {
        children.push(ui.flex(#{
            class: "entry",
            on_click: ui.action.exec(entry[1]),
            children: [ui.text(#{ text: entry[0] })],
        }));
    }
    children.push(ui.flex(#{
        class: "entry close",
        on_click: ui.action.surface("hide", "drawer"),
        children: [ui.text(#{ text: "Close" })],
    }));
    ui.flex(#{ class: "panel", children: children })
}
