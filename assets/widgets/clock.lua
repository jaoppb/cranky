local format = "%H:%M:%S"
local vertical_format = "%H\n%M"
local time_str = ""
local vertical_str = ""
local on_click = nil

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

function toggle_popup(ctx)
	sys.popup.toggle(ctx.monitor)
end

function refresh()
	time_str = sys.time.format(format)
	vertical_str = sys.time.format(vertical_format)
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
	if sys.popup.is_open(monitor) then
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
