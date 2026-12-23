local option_text = require("options")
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
		styles = { "card", "metrics_card" },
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

local function level_class(percent)
	if percent < 50 then
		return "progress"
	elseif percent < 80 then
		return "progress warning"
	end
	return "progress critical"
end

local function percent_text(percent)
	return sys.format.number(percent, 0) .. "%"
end

local function metric_row(label, percent, text, tooltip)
	local node = {
		class = "row",
		children = {
			ui.text({ class = "label", text = label }),
			ui.progress({ class = level_class(percent), value = percent / 100.0 }),
			ui.text({ class = "value", text = text }),
		},
	}
	if tooltip then
		node.tooltip = ui.flex({ class = "tooltip", children = { ui.text({ text = tooltip }) } })
	end
	return ui.flex(node)
end

-- A row of `used` bytes out of `total`, its text following the metric's mode.
local function usage_row(label, mode, used, total, prefix)
	local percent = percent_of(used, total)
	local text = mode == "absolute" and sys.format.bytes(used) or percent_text(percent)
	local tooltip = prefix .. sys.format.bytes(used) .. " / " .. sys.format.bytes(total)
	return metric_row(label, percent, text, tooltip)
end

local function cpu_row(s)
	local mode = s.config.cpu
	if not is_enabled("cpu", mode) then
		return nil
	end
	local max = mode == "percentage_nproc" and 100 * math.max(1, #s.per_core) or 100
	return metric_row("CPU", percent_of(s.cpu_usage, max), percent_text(s.cpu_usage))
end

local function memory_row(s)
	if not is_enabled("memory", s.config.memory) or s.memory_total <= 0 then
		return nil
	end
	return usage_row("RAM", s.config.memory, s.memory_used, s.memory_total, "")
end

local function swap_row(s)
	if not is_enabled("swap", s.config.swap) or s.swap_total <= 0 then
		return nil
	end
	return usage_row("SWP", s.config.swap, s.swap_used, s.swap_total, "")
end

local function disk_row(s)
	if not is_enabled("disk", s.config.disk) then
		return nil
	end
	local mount = s.config.disk_mount or "/"
	for _, disk in ipairs(s.disks) do
		if disk.mount_point == mount and disk.total_bytes > 0 then
			return usage_row("DSK", s.config.disk, disk.used_bytes, disk.total_bytes, mount .. ": ")
		end
	end
	return nil
end

local function temperature_row(s)
	if not is_enabled("temperature", s.config.temperature) or not s.temperature then
		return nil
	end
	local fahrenheit = s.config.temperature == "fahrenheit"
	local max = custom_max or (fahrenheit and 212 or 100)
	local text = sys.format.number(s.temperature, 0) .. (fahrenheit and "°F" or "°C")
	return metric_row("TMP", percent_of(s.temperature, max), text)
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
	return ui.flex({ class = "card", children = rows })
end
