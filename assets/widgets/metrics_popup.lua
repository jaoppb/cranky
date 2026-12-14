local state = nil
local sort = nil

function init() end

function metadata()
	return {
		subscriptions = { "metrics" },
		styles = { "metrics_popup" },
	}
end

function refresh()
	state = signals.metrics
end

-- The list the processes are shown by: what the user last picked, else `process_sort`.
local function current_sort()
	if sort then
		return sort
	end
	return (state and state.config and state.config.process_sort) or "cpu"
end

function toggle_sort(_)
	if current_sort() == "cpu" then
		sort = "memory"
	else
		sort = "cpu"
	end
end

local function format_bytes(bytes)
	local units = { "B", "KB", "MB", "GB", "TB" }
	local i = 1
	local amount = bytes
	while amount >= 1024 and i < #units do
		amount = amount / 1024
		i = i + 1
	end
	return string.format("%.1f %s", amount, units[i])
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

local function title(text)
	return ui.text({ class = "title", text = text })
end

local function bar_row(label, percent, value_text)
	return ui.flex({
		class = "row",
		children = {
			ui.text({ class = "label", text = label }),
			ui.progress({ class = level_class(percent), value = percent / 100.0 }),
			ui.text({ class = "value", text = value_text }),
		},
	})
end

local function text_row(label, value_text)
	return ui.flex({
		class = "row",
		children = {
			ui.text({ class = "label", text = label }),
			ui.text({ class = "value", text = value_text }),
		},
	})
end

local function append(rows, extra)
	for _, row in ipairs(extra) do
		table.insert(rows, row)
	end
end

local function cpu_rows(s)
	if s.config.cpu == "disabled" then
		return {}
	end
	local rows = { title("CPU") }
	local overall = percent_of(s.cpu_usage, s.config.cpu == "percentage_nproc" and 100 * math.max(1, #s.per_core) or 100)
	table.insert(rows, bar_row("All", overall, string.format("%.0f%%", s.cpu_usage)))
	for index, usage in ipairs(s.per_core) do
		table.insert(rows, bar_row(tostring(index - 1), percent_of(usage, 100), string.format("%.0f%%", usage)))
	end
	return rows
end

local function usage_row(label, used, total)
	local text = format_bytes(used) .. " / " .. format_bytes(total)
	return bar_row(label, percent_of(used, total), text)
end

local function memory_rows(s)
	local rows = { title("Memory"), usage_row("RAM", s.memory_used, s.memory_total) }
	if s.swap_total > 0 then
		table.insert(rows, usage_row("SWP", s.swap_used, s.swap_total))
	end
	return rows
end

local function process_row(process)
	return ui.flex({
		class = "process",
		children = {
			ui.text({ class = "pid", text = tostring(process.pid) }),
			ui.text({ class = "name", text = process.name }),
			ui.text({ class = "value", text = string.format("%.1f%%", process.cpu) }),
			ui.text({ class = "value", text = format_bytes(process.memory_bytes) }),
		},
	})
end

local function process_rows(s)
	local by = current_sort()
	local list = by == "memory" and s.processes.by_memory or s.processes.by_cpu
	local header = ui.text({
		class = "sort",
		text = "Processes (sorted by " .. (by == "memory" and "MEM" or "CPU") .. ")",
		on_click = ui.action.call("toggle_sort"),
	})
	local rows = { header }
	for _, process in ipairs(list or {}) do
		table.insert(rows, process_row(process))
	end
	if #rows == 1 then
		table.insert(rows, text_row("", "Sampling…"))
	end
	return rows
end

local function disk_rows(s)
	if #s.disks == 0 then
		return {}
	end
	local rows = { title("Disks") }
	for _, disk in ipairs(s.disks) do
		table.insert(rows, usage_row(disk.mount_point, disk.used_bytes, disk.total_bytes))
	end
	return rows
end

local function network_rows(s)
	if #s.interfaces == 0 then
		return {}
	end
	local rows = { title("Network") }
	for _, interface in ipairs(s.interfaces) do
		local text = string.format("▼%s/s ▲%s/s", format_bytes(interface.rx), format_bytes(interface.tx))
		table.insert(rows, text_row(interface.name, text))
	end
	return rows
end

local function sensor_rows(s)
	if #s.sensors == 0 then
		return {}
	end
	local unit = s.config.temperature == "fahrenheit" and "°F" or "°C"
	local rows = { title("Sensors") }
	for _, sensor in ipairs(s.sensors) do
		table.insert(rows, text_row(sensor.label, string.format("%.1f%s", sensor.temperature, unit)))
	end
	return rows
end

function render(monitor)
	if not state or not state.config then
		return ui.flex({ class = "root" })
	end
	local rows = {}
	append(rows, cpu_rows(state))
	append(rows, memory_rows(state))
	append(rows, process_rows(state))
	append(rows, disk_rows(state))
	append(rows, network_rows(state))
	append(rows, sensor_rows(state))
	return ui.flex({ class = "root", children = rows })
end
