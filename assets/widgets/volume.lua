local device = "sink"
local step = 5
local show_percentage = true
local audio = {}

-- The scroll distance that makes one step, a notch of a mouse wheel, and what each monitor has
-- scrolled towards the next one (positive is louder).
local NOTCH = 15
local scroll_sums = {}

-- The muted icon of each device, and the ones for the quiet, the middle and the loud third of
-- the range; a microphone has one icon at any level.
local ICONS = {
	sink = { muted = "󰖁", levels = { "󰕿", "󰖀", "󰕾" } },
	source = { muted = "󰍭", levels = { "󰍬", "󰍬", "󰍬" } },
}

local function warn_option(name, value, wanted, kept)
	sys.log.warn(string.format("volume: option %s = %s is not %s; keeping %s", name, tostring(value), wanted, tostring(kept)))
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
		styles = { "volume" },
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

local function icon_for(info)
	local icons = ICONS[device]
	if info.muted then
		return icons.muted
	end
	local index = math.min(3, math.floor(math.min(info.volume, 100) * 3 / 100) + 1)
	return icons.levels[index]
end

local function percent_text(value)
	return value .. "%"
end

local function class_of(class, info)
	return info.muted and (class .. " muted") or class
end

local function step_button(text, action)
	return ui.text({ class = "button", text = text, on_click = { left = ui.action.call(action) } })
end

local function tooltip_for(info)
	return ui.flex({
		class = "tooltip",
		children = {
			ui.text({ text = info.description }),
			ui.text({ text = percent_text(info.volume) }),
		},
	})
end

function render(monitor)
	local info = audio.available and audio[device]
	if not info then
		return ui.flex({ class = "container" })
	end

	local children = { ui.text({ class = class_of("icon", info), text = icon_for(info) }) }
	-- A vertical bar is too narrow for the percentage and the `-` and `+` areas.
	if bar.orientation ~= "vertical" then
		if show_percentage then
			table.insert(children, ui.text({ class = class_of("label", info), text = percent_text(info.volume) }))
		end
		table.insert(children, 1, step_button("-", "step_down"))
		table.insert(children, step_button("+", "step_up"))
	end

	return ui.flex({
		class = "container",
		on_click = { left = ui.action.call("toggle_device_mute") },
		on_scroll = ui.action.call("scrolled"),
		tooltip = tooltip_for(info),
		children = children,
	})
end
