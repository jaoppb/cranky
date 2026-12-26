local parts = require("parts")
local state = nil
local sort = nil

function init() end

function metadata()
	return {
		subscriptions = { "metrics" },
		styles = { "card", "parts", "metrics_popup" },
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

local function percent_of(used, total)
	if total <= 0 then
		return 0
	end
	return math.min(100, math.max(0, used / total * 100))
end

-- The classes of `base` with the level of `percent`: `warning` from 50, `critical` from 80.
local function levelled(base, percent)
	if percent < 50 then
		return base
	elseif percent < 80 then
		return base .. " warning"
	end
	return base .. " critical"
end

-- The longest a mount path and a process name are shown, in characters, the `…` included.
local MOUNT_CHARS = 14
local NAME_CHARS = 16
-- The longest mount the usual label column holds; a longer one widens the column of every disk.
local SHORT_LABEL_CHARS = 6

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

local function bar_row(label, percent, value_text)
	return ui.flex({
		class = "row",
		children = {
			ui.text({ class = levelled("label", percent), text = label }),
			ui.progress({ class = levelled("progress", percent), value = percent / 100.0 }),
			ui.text({ class = "value", text = value_text }),
		},
	})
end

-- A key and its value at both ends of the card; `level` is one more class of the key, or `""`.
local function pair_row(key, value_text, level)
	return ui.flex({
		class = "pair",
		children = {
			ui.text({ class = level == "" and "label key" or "label key " .. level, text = key }),
			ui.text({ class = "value", text = value_text }),
		},
	})
end

-- A heading band over a body of `rows`, the two nodes a section adds to its card.
local function section(band, class, rows)
	return { band, ui.flex({ class = "body " .. class, children = rows }) }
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
		table.insert(cores, bar_row(tostring(index - 1), percent_of(usage, 100), sys.format.number(usage, 0) .. "%"))
	end
	return section(parts.band("CPU"), "cpu", {
		bar_row("ALL", overall, sys.format.number(s.cpu_usage, 0) .. "%"),
		ui.grid({ class = #s.per_core > 16 and "cores wide" or "cores", children = cores }),
	})
end

local function usage_row(label, used, total)
	local text = sys.format.bytes(used) .. " / " .. sys.format.bytes(total)
	return bar_row(label, percent_of(used, total), text)
end

local function memory_rows(s)
	local rows = { usage_row("RAM", s.memory_used, s.memory_total) }
	if s.swap_total > 0 then
		table.insert(rows, usage_row("SWP", s.swap_used, s.swap_total))
	end
	return section(parts.band("MEMORY"), "memory", rows)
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
	local chip = ui.text({
		class = "chip",
		text = by == "memory" and "BY MEM" or "BY CPU",
		on_click = ui.action.call("toggle_sort"),
	})
	local rows = { process_row({ "PID", "NAME", "CPU", "MEM" }, "process heading") }
	for _, process in ipairs(list or {}) do
		local cpu = sys.format.number(process.cpu, 1) .. "%"
		table.insert(rows, process_row({ tostring(process.pid), sys.format.truncate(process.name, NAME_CHARS), cpu, sys.format.bytes(process.memory_bytes) }, "process"))
	end
	if #rows == 1 then
		table.insert(rows, ui.text({ class = "empty", text = sys.format.remark("sampling.", "hold on.") }))
	end
	return section(parts.band("PROCESSES", { chip }), "processes", rows)
end

local function disk_rows(s)
	if #s.disks == 0 then
		return {}
	end
	local rows, long = {}, false
	for _, disk in ipairs(s.disks) do
		local mount = short_mount(disk.mount_point)
		long = long or utf8.len(mount) > SHORT_LABEL_CHARS
		table.insert(rows, usage_row(mount, disk.used_bytes, disk.total_bytes))
	end
	return section(parts.band("DISKS"), long and "disks long" or "disks", rows)
end

local function network_rows(s)
	if #s.interfaces == 0 then
		return {}
	end
	local rows = {}
	for _, interface in ipairs(s.interfaces) do
		local text = "󰜮" .. sys.format.bytes(interface.rx) .. "/s 󰜷" .. sys.format.bytes(interface.tx) .. "/s"
		table.insert(rows, pair_row(interface.name, text, ""))
	end
	return section(parts.band("NETWORK"), "network", rows)
end

-- The level of a temperature: `warning` from 70 °C, `critical` from 85 °C (158 and 185 °F).
local function temperature_level(degrees, fahrenheit)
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

local function sensor_rows(s)
	if #s.sensors == 0 then
		return {}
	end
	local fahrenheit = s.config.temperature == "fahrenheit"
	local unit = fahrenheit and "°F" or "°C"
	local rows = {}
	for _, sensor in ipairs(s.sensors) do
		local text = sys.format.number(sensor.temperature, 1) .. unit
		table.insert(rows, pair_row(sensor.label, text, temperature_level(sensor.temperature, fahrenheit)))
	end
	return section(parts.band("SENSORS"), "sensors", rows)
end

-- A card of the sections `sections`, added to `cards` unless every section is empty.
local function add_card(cards, sections)
	local rows = {}
	for _, section in ipairs(sections) do
		append(rows, section)
	end
	if #rows > 0 then
		table.insert(cards, ui.flex({ class = "card banded", children = rows }))
	end
end

function render(monitor)
	if not state or not state.config then
		return ui.grid({ class = "root frame" })
	end
	local cards = {}
	add_card(cards, { cpu_rows(state) })
	add_card(cards, { memory_rows(state), disk_rows(state) })
	add_card(cards, { process_rows(state) })
	add_card(cards, { network_rows(state), sensor_rows(state) })
	return ui.grid({ class = "root frame", children = cards })
end
