// A slider row of the built-in modules. It declares the `slider` style sheet, and the `card` and `parts` ones come with `parts`.
import "parts" as parts;

fn metadata() {
    #{ styles: ["slider"] }
}

// A card with `title` and the node `value` in its band, over the nodes `icon` and `slider`.
fn row(ui, title, icon, slider, value) {
    let body = ui.flex(#{ class: "row", children: [icon, slider] });
    parts::card(ui, parts::band(ui, title, [value]), [body])
}

// The control of a row: a slider from `min` to 100 at `value`, calling `on_change` with what it
// is moved to.
fn control(ui, value, min, on_change) {
    ui.slider(value, #{ class: "slider", min: min, max: 100, step: 1, on_change: on_change })
}

// The same, with the class `state`, such as `"muted"`, added to it.
fn control(ui, value, min, on_change, state) {
    let class = if state == "" { "slider" } else { "slider " + state };
    ui.slider(value, #{ class: class, min: min, max: 100, step: 1, on_change: on_change })
}
