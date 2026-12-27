-- The state of a module with no data yet.
local function empty_state()
	return {
		cpu = 0.0,
		cores = 0,
		ram_used = 0,
		ram_total = 0,
		swap_used = 0,
		swap_total = 0,
		net_tx = 0,
		net_rx = 0,
		temp = 0,
		disks = {},
		config = nil,
	}
end

local state = empty_state()

function init() end

function metadata()
	return {
		subscriptions = { "metrics", "processes" },
		styles = { "parts", "metrics" },
	}
end

-- The top processes are sampled only while some monitor shows the popup.
local function sync_process_watch()
	sys.metrics.watch_processes(sys.popup.any_open())
end

function toggle_popup(ctx)
	sys.popup.toggle(ctx.monitor)
	sync_process_watch()
end

-- The popup is already closed by the time this runs.
function on_popup_dismiss(_)
	sync_process_watch()
end

function refresh()
	if not signals.metrics then
		state = empty_state()
		return
	end
	state.cpu = signals.metrics.cpu_usage
	state.cores = #signals.metrics.per_core
	state.ram_used = signals.metrics.memory_used
	state.ram_total = signals.metrics.memory_total
	state.swap_used = signals.metrics.swap_used
	state.swap_total = signals.metrics.swap_total
	state.net_tx = signals.metrics.network_tx
	state.net_rx = signals.metrics.network_rx
	state.temp = signals.metrics.temperature
	state.disks = signals.metrics.disks
	state.config = signals.metrics.config
end

local function find_disk(disks, mount)
	for _, disk in ipairs(disks) do
		if disk.mount_point == mount then
			return disk
		end
	end
	return nil
end

-- The class a reading takes at `value`: `warning` from `warning` up, `critical` from `critical`.
local function level_of(value, warning, critical)
	if value >= critical then
		return "critical"
	elseif value >= warning then
		return "warning"
	end
	return nil
end

-- A usage reading: the text `amount` under the class its share of `percent` gives it.
local function percent_reading(label, percent, amount)
	return { label = label, level = level_of(percent, 50, 80), lines = { sys.format.number(amount, 0) } }
end

local function is_enabled(metric_name, global_mode)
	local options = config.module or config.options or {}
	if options[metric_name] == false then
		return false
	end
	if global_mode == nil or global_mode == "disabled" then
		return false
	end
	return true
end

-- A vertical bar holds four characters, so a reading there keeps a rounded number and the first
-- letter of its unit, in the next unit up when that is still too long.
local function compact_bytes(amount)
	local units = { "B", "K", "M", "G", "T" }
	local unit = 1
	while amount >= 1024 and unit < #units do
		amount = amount / 1024
		unit = unit + 1
	end
	local text = sys.format.number(amount, 0) .. units[unit]
	-- Rounding can reach 1024, which belongs to the next unit too.
	if (#text > 4 or text:find("^1024")) and unit < #units then
		text = sys.format.number(amount / 1024, 1) .. units[unit + 1]
	end
	return text
end

local function usage_reading(label, mode, used, total)
	if mode == "absolute" then
		local text = sys.format.bytes(used)
		if surface.orientation == "vertical" then
			text = compact_bytes(used)
		end
		return { label = label, lines = { text } }
	end
	local percent = 0
	if total > 0 then
		percent = (used / total) * 100
	end
	return percent_reading(label, percent, percent)
end

-- The temperature in `scale`, with the levels of the dashboard: 70 and 85 °C, 158 and 185 °F.
local function temperature_reading(scale)
	local unit, warning, critical = "°C", 70, 85
	if scale ~= "celsius" then
		unit, warning, critical = "°F", 158, 185
	end
	local decimals = 1
	if surface.orientation == "vertical" then
		unit, decimals = "°", 0
	end
	local value = state.temp and sys.format.number(state.temp, decimals) or "--"
	local level = state.temp and level_of(state.temp, warning, critical)
	return { label = "TMP", level = level, lines = { value .. unit } }
end

local function get_readings()
	local readings = {}
	if not state.config then
		return readings
	end

	if is_enabled("cpu", state.config.cpu) then
		local max = 100
		if state.config.cpu == "percentage_nproc" then
			max = 100 * math.max(1, state.cores)
		end
		-- `percentage_nproc` writes the sum over the cores, and its level follows the share of all.
		table.insert(readings, percent_reading("CPU", state.cpu / max * 100, state.cpu))
	end

	if is_enabled("memory", state.config.memory) then
		table.insert(readings, usage_reading("RAM", state.config.memory, state.ram_used, state.ram_total))
	end

	if is_enabled("swap", state.config.swap) and state.swap_total > 0 then
		table.insert(readings, usage_reading("SWP", state.config.swap, state.swap_used, state.swap_total))
	end

	local d = find_disk(state.disks, state.config.disk_mount or "/")
	if state.config.disk and is_enabled("disk", state.config.disk) and d then
		table.insert(readings, usage_reading("DSK", state.config.disk, d.used_bytes, d.total_bytes))
	end

	if state.config.network and is_enabled("network", state.config.network) then
		local lines = { "󰜮 " .. sys.format.bytes(state.net_rx) .. "/s 󰜷 " .. sys.format.bytes(state.net_tx) .. "/s" }
		if surface.orientation == "vertical" then
			-- An arrow beside a reading would not fit, so each takes a line of its own.
			lines = { "󰜮", compact_bytes(state.net_rx), "󰜷", compact_bytes(state.net_tx) }
		end
		table.insert(readings, { label = "NET", lines = lines })
	end

	if state.config.temperature and is_enabled("temperature", state.config.temperature) then
		table.insert(readings, temperature_reading(state.config.temperature))
	end

	return readings
end

function render(monitor)
	if not state.config then
		return ui.flex({ class = "container" })
	end

	local readings = get_readings()
	if #readings == 0 then
		return ui.flex({ class = "container" })
	end

	local children = {}
	for _, w in ipairs(readings) do
		local reading_children = { ui.text({ class = "label", text = w.label }) }
		for _, line in ipairs(w.lines) do
			table.insert(reading_children, ui.text({ class = "value", text = line }))
		end
		local class = w.level and "item " .. w.level or "item"
		table.insert(children, ui.flex({ class = class, children = reading_children }))
	end

	local node = {
		class = "container",
		on_click = ui.action.call("toggle_popup"),
		children = children,
	}
	if sys.popup.is_open(monitor) then
		node.popup = ui.popup({
			content = ui.module({ name = "metrics_popup", class = "metrics_popup" }),
			anchor = "bottom",
		})
	end
	return ui.flex(node)
end
