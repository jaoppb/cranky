local step = 5
local show_percentage = true
local brightness = {}
local show_popups = {}

-- The scroll distance that makes one step, a notch of a mouse wheel, and what each monitor has
-- scrolled towards the next one (positive is brighter).
local NOTCH = 15
local scroll_sums = {}

-- One icon for the dim, the middle and the bright third of the range.
local LEVEL_ICONS = { "󰃞", "󰃟", "󰃠" }

function init()
	local options = config.module or config.options or {}
	local value = options.step
	if value ~= nil then
		if type(value) == "number" and value > 0 and value <= 100 then
			step = value
		else
			sys.log.warn(string.format("brightness: option step = %s is not a number above 0 and at most 100; keeping %s", tostring(value), step))
		end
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
	return tostring(mon)
end

function toggle_popup(ctx)
	local key = get_monitor_key(ctx.monitor)
	show_popups[key] = not show_popups[key]
end

function on_popup_dismiss(ctx)
	show_popups[get_monitor_key(ctx.monitor)] = false
end

function refresh()
	brightness = signals.brightness or {}
end

-- Moves the monitor `mon` by `delta` points.
local function move(mon, delta)
	sys.brightness.step(get_monitor_key(mon), delta)
end

function step_up(ctx)
	local mon = ctx.monitor
	move(mon, step)
end

function step_down(ctx)
	local mon = ctx.monitor
	move(mon, -step)
end

-- Scrolling up, or to the right, is brighter. The distance adds up per monitor, so a touchpad
-- steps once for every notch it covers, and turning back drops what was left over.
function scrolled(ctx)
	local mon, axis, amount = ctx.monitor, ctx.axis, ctx.amount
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

local function icon_for(info)
	local index = math.min(3, math.floor(info.percent * 3 / 100) + 1)
	return LEVEL_ICONS[index]
end

local function percent_text(value)
	return value .. "%"
end

local function popup_row(name)
	return ui.flex({
		class = "row",
		children = {
			ui.text({ class = "name", text = name }),
			ui.text({ class = "button", text = "-", on_click = ui.action.call("popup_down", name) }),
			ui.slider(brightness[name].percent, {
				class = "slider",
				min = 1,
				max = 100,
				step = 1,
				on_change = ui.action.call("popup_slider", name),
			}),
			ui.text({ class = "button", text = "+", on_click = ui.action.call("popup_up", name) }),
			ui.text({ class = "value", text = percent_text(brightness[name].percent) }),
		},
	})
end

local function build_popup()
	local rows = {}
	for _, name in ipairs(monitor_names()) do
		table.insert(rows, popup_row(name))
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
	if show_popups[key] then
		node.popup = build_popup()
	end
	return ui.flex(node)
end
