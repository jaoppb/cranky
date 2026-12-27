// The glyphs the built-in modules draw for a volume, for a backlight and for notifications.

// The glyph of `device`, "sink" or "source", at `level` percent, or its muted one. A microphone
// has one glyph at any level.
fn volume(sys, device, muted, level) {
    if muted {
        return if device == "source" { "󰍭" } else { "󰖁" };
    }
    if device == "source" { return "󰍬"; }
    // One glyph for the quiet, the middle and the loud third of the range.
    sys.format.level(level, ["󰕿", "󰖀", "󰕾"])
}

// The glyph of a backlight at `percent`: one for the dim, the middle and the bright third.
fn brightness(sys, percent) {
    sys.format.level(percent, ["󰃞", "󰃟", "󰃠"])
}

// The bell of the notifications, crossed out while do not disturb is on.
fn notifications(muted) {
    if muted { "󰂛" } else { "󰂚" }
}
