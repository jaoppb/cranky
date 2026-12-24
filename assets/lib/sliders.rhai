// A slider row of the built-in modules. The `card` and `slider` style sheets draw it.

// A card holding an icon, a slider and the value as text, each a node the caller built.
fn slider_row(ui, icon, slider, value) {
    ui.flex(#{ class: "card row", children: [icon, slider, value] })
}

// A slider from `min` to 100 at `value`, calling `on_change` with what it is moved to.
fn slider(ui, value, min, on_change) {
    ui.slider(value, #{ class: "slider", min: min, max: 100, step: 1, on_change: on_change })
}
