local option_text = require("options")
local icons = require("icons")
local parts = require("parts")
local device = "sink"
local step = 5
local show_percentage = true
local audio = {}

-- The scroll distance that makes one step, a notch of a mouse wheel, and what each monitor has
-- scrolled towards the next one (positive is louder).
local NOTCH = 15
local scroll_sums = {}

local function warn_option(name, value, wanted, kept)
	sys.log.warn(option_text.rejected("volume", name, value, wanted, kept))
end

function init()
	local options = config.module or config.options or {}
	local target = options.device
	if target ~= nil then
		if target == "sink" or target == "source" then
			device = target
		else
			warn_option("device", target, '"sink" or "source"', device)
		end
	end
	local value = options.step
	if value ~= nil then
		if type(value) == "number" and value >= 1 and value <= 100 then
			step = value
		else
			warn_option("step", value, "a number from 1 to 100", step)
		end
	end
	local show = options.show_percentage
	if show ~= nil then
		if type(show) == "boolean" then
			show_percentage = show
		else
			warn_option("show_percentage", show, "true or false", show_percentage)
		end
	end
end

function metadata()
	return {
		subscriptions = { "audio" },
		styles = { "parts", "volume" },
	}
end

function refresh()
	audio = signals.audio or {}
end

function toggle_device_mute()
	sys.audio.toggle_mute(device)
end

function step_up()
	sys.audio.step_volume(device, step)
end

function step_down()
	sys.audio.step_volume(device, -step)
end

-- Scrolling up, or to the right, is louder. The distance adds up per monitor, so a touchpad
-- steps once for every notch it covers, and turning back drops what was left over.
function scrolled(ctx)
	local key, axis, amount = ctx.monitor, ctx.axis, ctx.amount
	if axis ~= "vertical" and axis ~= "horizontal" then
		return
	end
	local delta = (axis == "vertical") and -amount or amount
	local sum = scroll_sums[key] or 0
	if sum * delta < 0 then
		sum = 0
	end
	sum = sum + delta
	while sum >= NOTCH do
		step_up()
		sum = sum - NOTCH
	end
	while sum <= -NOTCH do
		step_down()
		sum = sum + NOTCH
	end
	scroll_sums[key] = sum
end

-- The second line of the tooltip: the level, or that the device is muted.
local function level_line(info)
	if info.muted then
		return sys.format.remark("muted.", "finally.")
	end
	local fact = info.volume .. "%."
	if info.volume > 100 then
		return sys.format.remark(fact, "your ears, not mine.")
	end
	return sys.format.remark(fact, "loud enough.")
end

local function tooltip_for(info)
	return ui.flex({
		class = "tooltip",
		children = {
			ui.text({ class = "title", text = info.description }),
			ui.text({ text = level_line(info) }),
		},
	})
end

-- The class of the icon plate: muted wins over a level over 100%.
local function plate_class(info)
	if info.muted then
		return "muted"
	end
	return info.volume > 100 and "warning" or ""
end

local function value_text(info)
	if info.muted then
		return ui.text({ class = "value muted", text = "off" })
	end
	return ui.text({ class = "value", text = tostring(info.volume) })
end

function render(monitor)
	local info = audio.available and audio[device]
	if not info then
		return ui.flex({ class = "container empty" })
	end

	local glyph = icons.volume(device, info.muted, info.volume)
	local children = { parts.icon_plate(plate_class(info), glyph) }
	if show_percentage then
		table.insert(children, value_text(info))
	end

	return ui.flex({
		class = "container",
		on_click = { left = ui.action.call("toggle_device_mute") },
		on_scroll = ui.action.call("scrolled"),
		tooltip = tooltip_for(info),
		children = children,
	})
end
