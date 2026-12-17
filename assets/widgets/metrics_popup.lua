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

-- The longest a mount path and a process name are shown, in characters, the `…` included.
local MOUNT_CHARS = 14
local NAME_CHARS = 16

-- `path` cut from the front to `MOUNT_CHARS` characters: whole leading components go first, then
-- characters of the last one; the cut starts with `…`, and whitespace at the cut is dropped.
local function short_mount(path)
	if utf8.len(path) <= MOUNT_CHARS then
		return path
	end
	local tail = nil
	local slash = path:find("/", 2, true)
	while slash and not tail do
		if utf8.len(path, slash) < MOUNT_CHARS then
			tail = path:sub(slash)
		end
		slash = path:find("/", slash + 1, true)
	end
	if not tail then
		tail = path:sub(utf8.offset(path, -(MOUNT_CHARS - 1)))
	end
	return "…" .. tail:gsub("^(/?)[ \t]+", "%1")
end

-- `name` cut from the end to `NAME_CHARS` characters, ending in `…` without whitespace before it.
local function short_name(name)
	if utf8.len(name) <= NAME_CHARS then
		return name
	end
	local head = name:sub(1, utf8.offset(name, NAME_CHARS) - 1)
	return head:gsub("[ \t]+$", "") .. "…"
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

-- A key and its value at both ends of the card.
local function pair_row(key, value_text, value_class)
	return ui.flex({
		class = "pair",
		children = {
			ui.text({ class = "key", text = key }),
			ui.text({ class = value_class or "value", text = value_text }),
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
	local overall = percent_of(s.cpu_usage, s.config.cpu == "percentage_nproc" and 100 * math.max(1, #s.per_core) or 100)
	local cores = {}
	for index, usage in ipairs(s.per_core) do
		table.insert(cores, bar_row(tostring(index - 1), percent_of(usage, 100), string.format("%.0f%%", usage)))
	end
	return {
		title("CPU"),
		bar_row("All", overall, string.format("%.0f%%", s.cpu_usage)),
		ui.grid({ class = #s.per_core > 16 and "cores wide" or "cores", children = cores }),
	}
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

local function process_row(cells, class)
	return ui.flex({
		class = class,
		children = {
			ui.text({ class = "pid", text = cells[1] }),
			ui.text({ class = "name", text = cells[2] }),
			ui.text({ class = "cpu", text = cells[3] }),
			ui.text({ class = "mem", text = cells[4] }),
		},
	})
end

local function process_rows(s)
	local by = current_sort()
	local list = by == "memory" and s.processes.by_memory or s.processes.by_cpu
	local header = ui.flex({
		class = "header",
		children = {
			title("Processes"),
			ui.text({
				class = "sort",
				text = by == "memory" and "by MEM" or "by CPU",
				on_click = ui.action.call("toggle_sort"),
			}),
		},
	})
	local rows = { header, process_row({ "PID", "Name", "CPU", "MEM" }, "process heading") }
	for _, process in ipairs(list or {}) do
		local cpu = string.format("%.1f%%", process.cpu)
		table.insert(rows, process_row({ tostring(process.pid), short_name(process.name), cpu, format_bytes(process.memory_bytes) }, "process"))
	end
	if #rows == 2 then
		table.insert(rows, ui.text({ class = "empty", text = "Sampling…" }))
	end
	return rows
end

local function disk_rows(s)
	if #s.disks == 0 then
		return {}
	end
	local rows = { title("Disks") }
	for _, disk in ipairs(s.disks) do
		table.insert(rows, usage_row(short_mount(disk.mount_point), disk.used_bytes, disk.total_bytes))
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
		table.insert(rows, pair_row(interface.name, text))
	end
	return rows
end

-- The class of a temperature: `warning` from 70 °C, `critical` from 85 °C (158 and 185 °F).
local function temperature_class(degrees, fahrenheit)
	local warning, critical = 70, 85
	if fahrenheit then
		warning, critical = 158, 185
	end
	if degrees >= critical then
		return "value critical"
	elseif degrees >= warning then
		return "value warning"
	end
	return "value"
end

local function sensor_rows(s)
	if #s.sensors == 0 then
		return {}
	end
	local fahrenheit = s.config.temperature == "fahrenheit"
	local unit = fahrenheit and "°F" or "°C"
	local rows = { title("Sensors") }
	for _, sensor in ipairs(s.sensors) do
		local text = string.format("%.1f%s", sensor.temperature, unit)
		table.insert(rows, pair_row(sensor.label, text, temperature_class(sensor.temperature, fahrenheit)))
	end
	return rows
end

-- A card of the sections `sections`, added to `cards` unless every section is empty.
local function add_card(cards, sections)
	local rows = {}
	for _, section in ipairs(sections) do
		append(rows, section)
	end
	if #rows > 0 then
		table.insert(cards, ui.flex({ class = "card", children = rows }))
	end
end

function render(monitor)
	if not state or not state.config then
		return ui.grid({ class = "root" })
	end
	local cards = {}
	add_card(cards, { cpu_rows(state) })
	add_card(cards, { memory_rows(state), disk_rows(state) })
	add_card(cards, { process_rows(state) })
	add_card(cards, { network_rows(state), sensor_rows(state) })
	return ui.grid({ class = "root", children = cards })
end
