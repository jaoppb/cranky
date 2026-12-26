local option_text = require("options")
local parts = require("parts")
local state = nil

-- The `temperature_max` option, unset until a number above 0 is given.
local custom_max = nil

function init()
	local options = config.module or config.options or {}
	local value = options.temperature_max
	if value == nil then
		return
	end
	if type(value) == "number" and value > 0 then
		custom_max = value
	else
		sys.log.warn(option_text.rejected("metrics_card", "temperature_max", value, "a number above 0", "the default"))
	end
end

function metadata()
	return {
		subscriptions = { "metrics" },
		styles = { "card", "parts", "metrics_card" },
	}
end

function refresh()
	state = signals.metrics
end

local function is_enabled(metric_name, mode)
	local options = config.module or config.options or {}
	return options[metric_name] ~= false and mode ~= nil and mode ~= "disabled"
end

local function percent_of(used, total)
	if total <= 0 then
		return 0
	end
	return math.min(100, math.max(0, used / total * 100))
end

-- The level of a reading at `percent` of its scale: `warning` from 50, `critical` from 80.
local function level_of(percent)
	if percent < 50 then
		return ""
	elseif percent < 80 then
		return "warning"
	end
	return "critical"
end

local function percent_text(percent)
	return sys.format.number(percent, 0) .. "%"
end

-- A tile: the plate of `label` over `value`. A warning colours the plate, a critical level the
-- whole tile. `extra` may name one more class of the value and the tooltip text.
local function tile(label, value, level, extra)
	local plate = level == "" and "label" or "label " .. level
	local node = {
		class = level == "critical" and "tile critical" or "tile",
		children = {
			ui.text({ class = plate, text = label }),
			ui.text({ class = extra.class or "value", text = value }),
		},
	}
	if extra.tooltip then
		node.tooltip = ui.flex({ class = "tooltip", children = { ui.text({ text = extra.tooltip }) } })
	end
	return ui.flex(node)
end

-- A tile of `used` bytes out of `total`, its text following the metric's mode.
local function usage_tile(label, mode, usage)
	local percent = percent_of(usage.used, usage.total)
	local absolute = mode == "absolute"
	local value = absolute and sys.format.bytes(usage.used) or percent_text(percent)
	local fact = usage.prefix .. sys.format.bytes(usage.used) .. " of " .. sys.format.bytes(usage.total) .. "."
	if label == "RAM" and percent >= 80 then
		fact = sys.format.remark(fact, "close something.")
	end
	local extra = { class = absolute and "value bytes" or "value", tooltip = fact }
	return tile(label, value, level_of(percent), extra)
end

local function cpu_row(s)
	local mode = s.config.cpu
	if not is_enabled("cpu", mode) then
		return nil
	end
	local max = mode == "percentage_nproc" and 100 * math.max(1, #s.per_core) or 100
	return tile("CPU", percent_text(s.cpu_usage), level_of(percent_of(s.cpu_usage, max)), {})
end

local function memory_row(s)
	if not is_enabled("memory", s.config.memory) or s.memory_total <= 0 then
		return nil
	end
	return usage_tile("RAM", s.config.memory, { used = s.memory_used, total = s.memory_total, prefix = "" })
end

local function swap_row(s)
	if not is_enabled("swap", s.config.swap) or s.swap_total <= 0 then
		return nil
	end
	return usage_tile("SWP", s.config.swap, { used = s.swap_used, total = s.swap_total, prefix = "" })
end

local function disk_row(s)
	if not is_enabled("disk", s.config.disk) then
		return nil
	end
	local mount = s.config.disk_mount or "/"
	for _, disk in ipairs(s.disks) do
		if disk.mount_point == mount and disk.total_bytes > 0 then
			local usage = { used = disk.used_bytes, total = disk.total_bytes, prefix = mount .. ": " }
			return usage_tile("DSK", s.config.disk, usage)
		end
	end
	return nil
end

-- The level of `degrees`: against `temperature_max` when it is set, else `warning` from 70 °C
-- and `critical` from 85 °C (158 and 185 °F).
local function temperature_level(degrees, fahrenheit)
	if custom_max then
		return level_of(percent_of(degrees, custom_max))
	end
	local warning, critical = 70, 85
	if fahrenheit then
		warning, critical = 158, 185
	end
	if degrees >= critical then
		return "critical"
	elseif degrees >= warning then
		return "warning"
	end
	return ""
end

local function temperature_row(s)
	if not is_enabled("temperature", s.config.temperature) or not s.temperature then
		return nil
	end
	local fahrenheit = s.config.temperature == "fahrenheit"
	local text = sys.format.number(s.temperature, 0) .. (fahrenheit and "°F" or "°C")
	return tile("TMP", text, temperature_level(s.temperature, fahrenheit), {})
end

function render(monitor)
	if not state or not state.config then
		return ui.flex({ class = "container" })
	end
	local rows = {}
	for _, build in ipairs({ cpu_row, memory_row, swap_row, disk_row, temperature_row }) do
		local row = build(state)
		if row then
			table.insert(rows, row)
		end
	end
	if #rows == 0 then
		return ui.flex({ class = "container" })
	end
	return parts.card(parts.band("SYSTEM"), rows)
end
