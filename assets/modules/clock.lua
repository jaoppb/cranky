local format = "%H:%M"
local vertical_format = "%H\n%M"
local date_format = "%a %d %b"
local vertical_date_format = "%a\n%d"
local time_str = ""
local date_str = ""
local vertical_str = ""
local vertical_date_str = ""
local on_click = nil

function init()
	local options = config.module or config.options or {}
	if options.format then
		format = options.format
	end
	if options.vertical_format then
		vertical_format = options.vertical_format
	end
	if options.date_format then
		date_format = options.date_format
	end
	if options.vertical_date_format then
		vertical_date_format = options.vertical_date_format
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

function toggle_popup(ctx)
	sys.popup.toggle(ctx.monitor)
end

function refresh()
	time_str = sys.format.time(format)
	vertical_str = sys.format.time(vertical_format)
	date_str = sys.format.time(date_format):upper()
	vertical_date_str = sys.format.time(vertical_date_format):upper()
end

-- Adds one text of class `class` to `children` per line of `text`, none for an empty `text`.
local function add_lines(children, class, text)
	if text == "" then
		return
	end
	for line in (text .. "\n"):gmatch("(.-)\n") do
		table.insert(children, ui.text({ class = class, text = line }))
	end
end

-- The time, then the date: on one row, or one line under the other in a vertical bar.
local function texts()
	local children = {}
	if surface.orientation == "vertical" then
		add_lines(children, "time", vertical_str)
		add_lines(children, "date", vertical_date_str)
	else
		table.insert(children, ui.text({ class = "time", text = time_str }))
		if date_str ~= "" then
			table.insert(children, ui.text({ class = "date", text = date_str }))
		end
	end
	return children
end

function render(monitor)
	local node = {
		class = "root",
		children = texts(),
		on_click = on_click,
	}
	if sys.popup.is_open(monitor) then
		node.popup = ui.popup({
			content = ui.module({ name = "calendar", class = "calendar" }),
			anchor = "bottom",
		})
	end
	return ui.flex(node)
end
