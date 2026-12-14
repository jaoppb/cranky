local step = 5
local show_percentage = true
local brightness = {}
local show_popups = {}

-- The scroll distance that makes one step, a notch of a mouse wheel, and what each monitor has
-- scrolled towards the next one (positive is brighter).
local NOTCH = 15
local scroll_sums = {}

-- The popup rows that can be clicked, one pair of buttons per monitor; the click of a script
-- function carries no monitor, so each row has functions of its own.
local MAX_ROWS = 4

-- One icon for the dim, the middle and the bright third of the range.
local LEVEL_ICONS = { "󰃞", "󰃟", "󰃠" }

function init()
	local options = config.module or config.options or {}
	if options.step then
		step = options.step
	end
	if options.show_percentage ~= nil then
		show_percentage = options.show_percentage
	end
end

function metadata()
	return {
		subscriptions = { "brightness" },
		styles = { "brightness" },
	}
end

local function get_monitor_key(mon)
	if type(mon) == "string" then
		return mon
	elseif type(mon) == "table" or type(mon) == "userdata" then
		return mon.name or mon.id or tostring(mon)
	end
	return "default"
end

function toggle_popup(mon)
	local key = (mon == nil) and "default" or get_monitor_key(mon)
	show_popups[key] = not show_popups[key]
end

function on_popup_dismiss(mon)
	if mon == nil or mon == "default" then
		show_popups = {}
	else
		show_popups[get_monitor_key(mon)] = false
	end
end

function refresh()
	brightness = signals.brightness or {}
end

-- Moves the monitor `mon` by `delta` points.
local function move(mon, delta)
	sys.brightness.step(get_monitor_key(mon), delta)
end

function step_up(mon)
	move(mon, step)
end

function step_down(mon)
	move(mon, -step)
end

-- Scrolling up, or to the right, is brighter. The distance adds up per monitor, so a touchpad
-- steps once for every notch it covers, and turning back drops what was left over.
function scrolled(mon, axis, amount)
	if axis ~= "vertical" and axis ~= "horizontal" then
		return
	end
	local key = get_monitor_key(mon)
	local delta = (axis == "vertical") and -amount or amount
	local sum = scroll_sums[key] or 0
	if sum * delta < 0 then
		sum = 0
	end
	sum = sum + delta
	while sum >= NOTCH do
		move(key, step)
		sum = sum - NOTCH
	end
	while sum <= -NOTCH do
		move(key, -step)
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

-- `popup_up_1`, `popup_down_1` and `popup_slider_1` move the first monitor of the popup, and so on.
for index = 1, MAX_ROWS do
	_G["popup_up_" .. index] = function()
		local name = monitor_names()[index]
		if name then
			sys.brightness.step(name, step)
		end
	end
	_G["popup_down_" .. index] = function()
		local name = monitor_names()[index]
		if name then
			sys.brightness.step(name, -step)
		end
	end
	-- The slider of the row sets the monitor to the value it was dragged or scrolled to.
	_G["popup_slider_" .. index] = function(_, value)
		local name = monitor_names()[index]
		if name then
			sys.brightness.set(name, value)
		end
	end
end

local function icon_for(info)
	local index = math.min(3, math.floor(info.percent * 3 / 100) + 1)
	return LEVEL_ICONS[index]
end

local function percent_text(value)
	return value .. "%"
end

local function popup_row(index, name)
	return ui.flex({
		class = "row",
		children = {
			ui.text({ class = "name", text = name }),
			ui.text({ class = "button", text = "-", on_click = ui.action.call("popup_down_" .. index) }),
			ui.slider(brightness[name].percent, {
				class = "slider",
				min = 1,
				max = 100,
				step = 1,
				on_change = ui.action.call("popup_slider_" .. index),
			}),
			ui.text({ class = "button", text = "+", on_click = ui.action.call("popup_up_" .. index) }),
			ui.text({ class = "value", text = percent_text(brightness[name].percent) }),
		},
	})
end

local function build_popup()
	local rows = {}
	for index, name in ipairs(monitor_names()) do
		if index <= MAX_ROWS then
			table.insert(rows, popup_row(index, name))
		end
	end
	return ui.popup({
		content = ui.flex({ class = "popup", children = rows }),
		anchor = "bottom",
	})
end

function render(monitor)
	local key = get_monitor_key(monitor)
	local info = brightness[key]
	if info == nil then
		return ui.flex({ class = "container" })
	end

	local children = { ui.text({ class = "icon", text = icon_for(info) }) }
	if show_percentage and bar.orientation ~= "vertical" then
		table.insert(children, ui.text({ class = "label", text = percent_text(info.percent) }))
	end

	-- A horizontal bar has `-` and `+` areas around the item; a vertical one is too narrow.
	if bar.orientation ~= "vertical" then
		table.insert(children, 1, ui.text({ class = "button", text = "-", on_click = { left = ui.action.call("step_down") } }))
		table.insert(children, ui.text({ class = "button", text = "+", on_click = { left = ui.action.call("step_up") } }))
	end

	local node = {
		class = "container",
		on_click = { left = ui.action.call("toggle_popup") },
		on_scroll = ui.action.call("scrolled"),
		children = children,
	}
	if bar.orientation == "vertical" then
		node.tooltip = ui.flex({
			class = "tooltip",
			children = { ui.text({ text = percent_text(info.percent) }) },
		})
	end
	if show_popups[key] or show_popups["default"] then
		node.popup = build_popup()
	end
	return ui.flex(node)
end
