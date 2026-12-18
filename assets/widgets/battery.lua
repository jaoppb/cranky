local low = 20
local critical = 10
local show_percentage = true
local battery = nil
local show_popups = {}

-- One icon per tenth of the charge, then the icon of a battery that is charging.
local LEVEL_ICONS = { "󰁺", "󰁻", "󰁼", "󰁽", "󰁾", "󰁿", "󰂀", "󰂁", "󰂂", "󰁹" }
local CHARGING_ICON = "󰂄"

local STATE_NAMES = {
	charging = "Charging",
	discharging = "Discharging",
	empty = "Empty",
	full = "Fully charged",
	pending_charge = "Pending charge",
	pending_discharge = "Pending discharge",
	unknown = "Unknown",
}

-- The option `name` when it is a number from 0 to 100; otherwise nil, with a warning that names it.
local function percent_option(options, name)
	local value = options[name]
	if value == nil then
		return nil
	end
	if type(value) == "number" and value >= 0 and value <= 100 then
		return value
	end
	sys.log.warn(string.format("battery: option %s = %s is not a number from 0 to 100; keeping %s", name, tostring(value), tostring(name == "low" and low or critical)))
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
		styles = { "battery" },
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
	battery = signals.battery
end

-- The style class of the charge: charging wins over low and critical.
local function level_class(info)
	if info.state == "charging" then
		return "charging"
	elseif info.percentage <= critical then
		return "critical"
	elseif info.percentage <= low then
		return "low"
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
	return math.floor(value + 0.5) .. "%"
end

local function duration_text(seconds)
	local minutes = math.floor(seconds / 60)
	if minutes < 60 then
		return minutes .. "m"
	end
	return string.format("%dh %02dm", math.floor(minutes / 60), minutes % 60)
end

-- The time until the battery is empty or full, whichever it is heading for.
local function remaining_text(info)
	local seconds = info.time_to_empty
	if info.state == "charging" then
		seconds = info.time_to_full
	end
	if seconds == nil then
		return "Unknown"
	end
	return duration_text(seconds)
end

local function row(text)
	return ui.text({ class = "row", text = text })
end

local function popup_rows(info)
	local rows = {
		row("State: " .. (STATE_NAMES[info.state] or "Unknown")),
		row("Time remaining: " .. remaining_text(info)),
		row(string.format("Power: %.1f W", info.power_draw_w)),
	}
	if info.health_pct ~= nil then
		table.insert(rows, row("Health: " .. percent_text(info.health_pct)))
	end
	if #info.devices > 1 then
		for _, device in ipairs(info.devices) do
			local state = STATE_NAMES[device.state] or "Unknown"
			table.insert(rows, row(device.name .. ": " .. percent_text(device.percentage) .. " (" .. state .. ")"))
		end
	end
	return rows
end

local function build_popup(info)
	return ui.popup({
		content = ui.flex({ class = "popup", children = popup_rows(info) }),
		anchor = "bottom",
	})
end

function render(monitor)
	local info = battery
	if info == nil or not info.present then
		return ui.flex({ class = "container" })
	end

	local class = level_class(info)
	local children = { ui.text({ class = class, text = icon_for(info) }) }
	if show_percentage and bar.orientation ~= "vertical" then
		table.insert(children, ui.text({ class = class, text = percent_text(info.percentage) }))
	end

	local node = {
		class = "container",
		on_click = ui.action.call("toggle_popup"),
		children = children,
	}
	if bar.orientation == "vertical" then
		node.tooltip = ui.flex({
			class = "tooltip",
			children = { ui.text({ text = percent_text(info.percentage) }) },
		})
	end
	local key = get_monitor_key(monitor)
	if show_popups[key] then
		node.popup = build_popup(info)
	end
	return ui.flex(node)
end
