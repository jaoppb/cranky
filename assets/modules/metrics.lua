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
		styles = { "metrics" },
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

local function get_progress_class(percent)
	if percent < 50 then
		return "progress"
	elseif percent < 80 then
		return "progress warning"
	else
		return "progress critical"
	end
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

-- A vertical bar holds five characters, so a reading there keeps a rounded number and the first
-- letter of its unit, in the next unit up when that is still too long.
local function compact_bytes(prefix, amount, room)
	local units = { "B", "K", "M", "G", "T" }
	local unit = 1
	while amount >= 1024 and unit < #units do
		amount = amount / 1024
		unit = unit + 1
	end
	local text = sys.format.number(amount, 0) .. units[unit]
	-- Rounding can reach 1024, which belongs to the next unit too.
	if (#text > room or text:find("^1024")) and unit < #units then
		text = sys.format.number(amount / 1024, 1) .. units[unit + 1]
	end
	return prefix .. text
end

local function usage_reading(label, mode, used, total)
	if mode == "absolute" then
		local text = sys.format.bytes(used)
		if bar.orientation == "vertical" then
			text = compact_bytes("", used, 5)
		end
		return { type = "text", label = label, lines = { text } }
	end
	local percent = 0
	if total > 0 then
		percent = (used / total) * 100
	end
	return { type = "bar", label = label, value = percent, max = 100 }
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
		table.insert(readings, { type = "bar", label = "CPU", value = state.cpu, max = max })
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
		local lines = { "▼" .. sys.format.bytes(state.net_rx) .. "/s ▲" .. sys.format.bytes(state.net_tx) .. "/s" }
		if bar.orientation == "vertical" then
			-- The arrow takes one of the five characters.
			lines = { compact_bytes("▼", state.net_rx, 4), compact_bytes("▲", state.net_tx, 4) }
		end
		table.insert(readings, { type = "text", label = "NET", lines = lines })
	end

	if state.config.temperature and is_enabled("temperature", state.config.temperature) then
		local unit = state.config.temperature == "celsius" and "°C" or "°F"
		local decimals = 1
		if bar.orientation == "vertical" then
			unit, decimals = "°", 0
		end
		local value = state.temp and sys.format.number(state.temp, decimals) or "--"
		table.insert(readings, { type = "text", label = "TMP", lines = { value .. unit } })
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
	local orientation = bar.orientation == "vertical" and "vertical" or "horizontal"

	for i, w in ipairs(readings) do
		local reading_children = {}

		table.insert(
			reading_children,
			ui.text({
				class = "label",
				text = w.label,
			})
		)

		if w.type == "bar" then
			local percent = math.min(100, math.max(0, w.value / w.max * 100))
			table.insert(
				reading_children,
				ui.progress({
					class = get_progress_class(percent),
					value = percent / 100.0,
					orientation = orientation,
				})
			)
		elseif w.type == "text" then
			for _, line in ipairs(w.lines) do
				table.insert(
					reading_children,
					ui.text({
						class = "value",
						text = line,
					})
				)
			end
		end

		table.insert(
			children,
			ui.flex({
				class = "item",
				children = reading_children,
			})
		)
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
