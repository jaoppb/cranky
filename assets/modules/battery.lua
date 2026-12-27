local option_text = require("options")
local parts = require("parts")
local low = 20
local critical = 10
local show_percentage = true
local battery = nil

-- One icon per tenth of the charge, then the icon of a battery that is charging.
local LEVEL_ICONS = { "󰁺", "󰁻", "󰁼", "󰁽", "󰁾", "󰁿", "󰂀", "󰂁", "󰂂", "󰁹" }
local CHARGING_ICON = "󰂄"

local STATE_NAMES = {
	charging = "charging",
	discharging = "discharging",
	empty = "empty",
	full = "full",
	pending_charge = "pending charge",
	pending_discharge = "pending discharge",
	unknown = "unknown",
}

-- The class of the icon plate at each level; a normal charge has none.
local PLATE_CLASSES = { charging = "ok", warning = "warning", critical = "critical", normal = "" }

-- The option `name` when it is a number from 0 to 100; otherwise nil, with a warning that names it.
local function percent_option(options, name)
	local value = options[name]
	if value == nil then
		return nil
	end
	if type(value) == "number" and value >= 0 and value <= 100 then
		return value
	end
	local kept = name == "low" and low or critical
	sys.log.warn(option_text.rejected("battery", name, value, "a number from 0 to 100", kept))
	return nil
end

function init()
	local options = config.module or config.options or {}
	local new_low = percent_option(options, "low")
	local new_critical = percent_option(options, "critical")
	if (new_critical or critical) > (new_low or low) then
		-- The pair would cross, so each option given is refused and keeps its default.
		for name, value in pairs({ low = new_low, critical = new_critical }) do
			sys.log.warn(string.format("battery: option %s = %s would put critical above low; keeping the default", name, tostring(value)))
		end
		new_low, new_critical = nil, nil
	end
	low = new_low or low
	critical = new_critical or critical
	if options.show_percentage ~= nil then
		show_percentage = options.show_percentage
	end
end

function metadata()
	return {
		subscriptions = { "battery" },
		styles = { "parts", "battery" },
	}
end

function toggle_popup(ctx)
	sys.popup.toggle(ctx.monitor)
end

function refresh()
	battery = signals.battery
end

-- The style class of the charge: charging wins over low and critical.
local function level_class(info)
	if info.state == "charging" then
		return "charging"
	elseif info.percentage <= critical then
		return "critical"
	elseif info.percentage <= low then
		return "warning"
	end
	return "normal"
end

local function icon_for(info)
	if info.state == "charging" then
		return CHARGING_ICON
	end
	local index = math.min(10, math.floor(info.percentage / 10) + 1)
	return LEVEL_ICONS[index]
end

local function percent_text(value)
	return sys.format.number(value, 0) .. "%"
end

local function duration_text(seconds)
	local minutes = math.floor(seconds / 60)
	if minutes < 60 then
		return minutes .. "m"
	end
	return math.floor(minutes / 60) .. "h " .. sys.format.pad(minutes % 60, 2) .. "m"
end

-- The time until the battery is empty or full, whichever it is heading for.
local function remaining_text(info)
	local seconds = info.time_to_empty
	if info.state == "charging" then
		seconds = info.time_to_full
	end
	if seconds == nil then
		return sys.format.remark("unknown", "guess.")
	end
	return duration_text(seconds)
end

-- The cells of one popup row: a label and what it reads.
local function row(label, value)
	return { ui.text({ class = "key", text = label }), ui.text({ class = "value", text = value }) }
end

local function popup_rows(info)
	local rows = {
		row("STATE", STATE_NAMES[info.state] or "unknown"),
		row("LEFT", remaining_text(info)),
		row("POWER", sys.format.number(info.power_draw_w, 1) .. " W"),
	}
	if info.health_pct ~= nil then
		table.insert(rows, row("HEALTH", percent_text(info.health_pct)))
	end
	if #info.devices > 1 then
		for _, device in ipairs(info.devices) do
			local state = STATE_NAMES[device.state] or "unknown"
			table.insert(rows, row(device.name, percent_text(device.percentage) .. ", " .. state))
		end
	end
	return rows
end

-- One grid of every row, so that the values stay aligned however long a device's name is.
local function build_popup(info)
	local cells = {}
	for _, cell_pair in ipairs(popup_rows(info)) do
		for _, cell in ipairs(cell_pair) do
			table.insert(cells, cell)
		end
	end
	return ui.popup({
		content = ui.grid({ class = "popup frame", children = cells }),
		anchor = "bottom",
	})
end

-- The tooltip's line: the charge, and what to do about it when it runs out. A charging battery
-- reads as a normal one.
local function tooltip_line(info)
	local level = level_class(info)
	local fact = "battery " .. percent_text(info.percentage) .. "."
	if level == "critical" then
		return sys.format.remark(fact .. " plug it in.", "now would be good.")
	elseif level == "warning" then
		return sys.format.remark(fact, "you knew.")
	end
	return sys.format.remark(fact, "fine.")
end

function render(monitor)
	local info = battery
	if info == nil or not info.present then
		return ui.flex({ class = "container empty" })
	end

	local class = level_class(info)
	local children = { parts.icon_plate(PLATE_CLASSES[class], icon_for(info)) }
	if show_percentage then
		table.insert(children, ui.text({ class = "value", text = sys.format.number(info.percentage, 0) }))
	end

	local node = {
		class = "container " .. class,
		on_click = ui.action.call("toggle_popup"),
		children = children,
	}
	if surface.orientation == "vertical" then
		node.tooltip = ui.flex({ class = "tooltip", children = { ui.text({ text = tooltip_line(info) }) } })
	end
	if sys.popup.is_open(monitor) then
		node.popup = build_popup(info)
	end
	return ui.flex(node)
end
