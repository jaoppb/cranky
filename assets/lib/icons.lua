-- The glyphs the built-in widgets draw for a volume and for a backlight.
local icons = {}

-- The muted glyph of each device, and the ones for the quiet, the middle and the loud third of
-- the range; a microphone has one glyph at any level.
local VOLUME = {
	sink = { muted = "󰖁", levels = { "󰕿", "󰖀", "󰕾" } },
	source = { muted = "󰍭", levels = { "󰍬" } },
}

-- One glyph for the dim, the middle and the bright third of the backlight.
local BRIGHTNESS = { "󰃞", "󰃟", "󰃠" }

-- The glyph of `device`, "sink" or "source", at `level` percent, or its muted one.
function icons.volume(device, muted, level)
	if muted then
		return VOLUME[device].muted
	end
	return sys.format.level(level, VOLUME[device].levels)
end

-- The glyph of a backlight at `percent`.
function icons.brightness(percent)
	return sys.format.level(percent, BRIGHTNESS)
end

return icons
