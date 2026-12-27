local option_text = require("options")
local icons = require("icons")
local parts = require("parts")
local step = 5
local show_percentage = true
local brightness = {}

-- The scroll distance that makes one step, a notch of a mouse wheel, and what each monitor has
-- scrolled towards the next one (positive is brighter).
local NOTCH = 15
local scroll_sums = {}

function init()
	local options = config.module or config.options or {}
	local value = options.step
	if value ~= nil then
		if type(value) == "number" and value > 0 and value <= 100 then
			step = value
		else
			sys.log.warn(option_text.rejected("brightness", "step", value, "a number above 0 and at most 100", step))
		end
	end
	if options.show_percentage ~= nil then
		show_percentage = options.show_percentage
	end
end

function metadata()
	return {
		subscriptions = { "brightness" },
		styles = { "parts", "slider", "brightness" },
	}
end

function toggle_popup(ctx)
	sys.popup.toggle(ctx.monitor)
end

function refresh()
	brightness = signals.brightness or {}
end

function step_up(ctx)
	sys.brightness.step(ctx.monitor, step)
end

function step_down(ctx)
	sys.brightness.step(ctx.monitor, -step)
end

-- Scrolling up, or to the right, is brighter. The distance adds up per monitor, so a touchpad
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
		step_up(ctx)
		sum = sum - NOTCH
	end
	while sum <= -NOTCH do
		step_down(ctx)
		sum = sum + NOTCH
	end
	scroll_sums[key] = sum
end

-- The names of the monitors that have a backlight, in order.
local function monitor_names()
	local names = {}
	for name, _ in pairs(brightness) do
		table.insert(names, name)
	end
	table.sort(names)
	return names
end

-- The buttons and the slider of a popup row are bound to the name of the row's monitor, which
-- the functions get after the context.
function popup_up(_, name)
	sys.brightness.step(name, step)
end

function popup_down(_, name)
	sys.brightness.step(name, -step)
end

-- The slider of a row sets its monitor to the value it was dragged or scrolled to.
function popup_slider(ctx, name)
	sys.brightness.set(name, ctx.value)
end

-- The cells of one monitor's row: its name, `-`, its slider, `+` and its level.
local function popup_cells(name)
	local function button(glyph, action)
		return ui.flex({ class = "button", on_click = ui.action.call(action, name), children = { ui.text(glyph) } })
	end
	return {
		ui.text({ class = "label name", text = name }),
		button("-", "popup_down"),
		ui.slider(brightness[name].percent, {
			class = "slider",
			min = 1,
			max = 100,
			step = 1,
			on_change = ui.action.call("popup_slider", name),
		}),
		button("+", "popup_up"),
		ui.text({ class = "value", text = tostring(brightness[name].percent) }),
	}
end

-- One grid of every row, so that the columns stay aligned however long a name is.
local function build_popup()
	local cells = {}
	for _, name in ipairs(monitor_names()) do
		for _, cell in ipairs(popup_cells(name)) do
			table.insert(cells, cell)
		end
	end
	return ui.popup({
		content = ui.grid({ class = "popup frame", children = cells }),
		anchor = "bottom",
	})
end

function render(monitor)
	local info = brightness[monitor.id]
	if info == nil then
		return ui.flex({ class = "container empty" })
	end

	local children = { parts.icon_plate("", icons.brightness(info.percent)) }
	if show_percentage then
		table.insert(children, ui.text({ class = "value", text = tostring(info.percent) }))
	end

	local node = {
		class = "container",
		on_click = { left = ui.action.call("toggle_popup") },
		on_scroll = ui.action.call("scrolled"),
		children = children,
	}
	if surface.orientation == "vertical" then
		local line = sys.format.remark("brightness " .. info.percent .. "%.", "squint less.")
		node.tooltip = ui.flex({ class = "tooltip", children = { ui.text({ text = line }) } })
	end
	if sys.popup.is_open(monitor) then
		node.popup = build_popup()
	end
	return ui.flex(node)
end
