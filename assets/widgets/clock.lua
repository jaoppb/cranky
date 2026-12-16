local format = "%H:%M:%S"
local vertical_format = "%H\n%M"
local time_str = ""
local vertical_str = ""
local on_click = nil
local show_popups = {}

function init()
	local options = config.module or config.options or {}
	if options.format then
		format = options.format
	end
	if options.vertical_format then
		vertical_format = options.vertical_format
	end
	if options.on_click then
		on_click = ui.action.exec(options.on_click)
	else
		on_click = ui.action.call("toggle_popup")
	end
end

function metadata()
	return {
		subscriptions = { "time" },
		styles = { "clock" },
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
	local time = signals.time
	if type(time) == "table" then
		local ts = os.time({
			year = time.year,
			month = time.month,
			day = time.day,
			hour = time.hour,
			min = time.minute,
			sec = time.second,
		})
		time_str = os.date(format, ts)
		vertical_str = os.date(vertical_format, ts)
	else
		time_str = os.date(format)
		vertical_str = os.date(vertical_format)
	end
end

-- One centred text per line of `vertical_str`, in a column.
local function vertical_node(node)
	local lines = {}
	for line in (vertical_str .. "\n"):gmatch("(.-)\n") do
		table.insert(lines, ui.text({ text = line }))
	end
	node.children = lines
	return node
end

function render(monitor)
	local node = {
		class = "time",
		text = time_str,
		on_click = on_click,
	}
	if bar.orientation == "vertical" then
		node.text = nil
		node = vertical_node(node)
	end
	local key = get_monitor_key(monitor)
	local is_open = show_popups[key]
	if is_open then
		node.popup = ui.popup({
			content = ui.module({ name = "calendar", class = "calendar" }),
			anchor = "bottom",
		})
	end
	if bar.orientation == "vertical" then
		return ui.flex(node)
	end
	return ui.text(node)
end
