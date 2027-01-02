// The shared parts of the built-in modules that are more than a class: the heading band, the
// card under it and the icon plate. It declares the `card` and `parts` style sheets that draw them.

fn metadata() {
    #{ styles: ["card", "parts"] }
}

// A heading band holding `title` alone.
fn band(ui, title) {
    ui.flex(#{ class: "band", children: [ui.text(#{ class: "title", text: title })] })
}

// A heading band: `title` on the left and the nodes of the array `trailing` on the right.
fn band(ui, title, trailing) {
    let right = ui.flex(#{ class: "trailing", children: trailing });
    ui.flex(#{ class: "band", children: [ui.text(#{ class: "title", text: title }), right] })
}

// The same with the node `lead` before the title, when it is not `()`.
fn band(ui, title, trailing, lead) {
    if lead == () {
        return band(ui, title, trailing);
    }
    let heading = ui.flex(#{ class: "lead", children: [lead, ui.text(#{ class: "title", text: title })] });
    let right = ui.flex(#{ class: "trailing", children: trailing });
    ui.flex(#{ class: "band", children: [heading, right] })
}

// A card: the band `band` over a body of the nodes of the array `children`.
fn card(ui, band, children) {
    ui.flex(#{ class: "card banded", children: [band, ui.flex(#{ class: "body", children: children })] })
}

// An icon plate holding `glyph`, with the classes `class` adds (`""` for none), and the click
// action `on_click` when it is not `()`.
fn icon_plate(ui, class, glyph, on_click) {
    let plate = #{
        class: if class == "" { "icon" } else { "icon " + class },
        children: [ui.text(glyph)]
    };
    if on_click != () {
        plate.on_click = #{ left: on_click };
    }
    ui.flex(plate)
}
