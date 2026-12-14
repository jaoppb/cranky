local state = {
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
local show_popups = {}

function init() end

function metadata()
	return {
		subscriptions = { "metrics", "processes" },
		styles = { "metrics" },
	}
end

local function get_monitor_key(mon)
	if type(mon) == "string" then
		return mon
	elseif type(mon) == "table" or type(mon) == "userdata" then
		return mon.name or mon.id or tostring(mon)
	end
	return "default"
end

-- The top processes are sampled only while some monitor shows the popup.
local function sync_process_watch()
	sys.metrics.watch_processes(next(show_popups) ~= nil)
end

function toggle_popup(ctx)
	local mon = ctx.monitor
	local key = (mon == nil) and "default" or get_monitor_key(mon)
	if show_popups[key] then
		show_popups[key] = nil
	else
		show_popups[key] = true
	end
	sync_process_watch()
end

function on_popup_dismiss(ctx)
	local mon = ctx.monitor
	if mon == nil or mon == "default" then
		show_popups = {}
	else
		show_popups[get_monitor_key(mon)] = nil
	end
	sync_process_watch()
end

function refresh()
	if signals.metrics then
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

local function usage_widget(label, mode, used, total)
	if mode == "absolute" then
		return { type = "text", label = label, text = format_bytes(used) }
	end
	local percent = 0
	if total > 0 then
		percent = (used / total) * 100
	end
	return { type = "bar", label = label, value = percent, max = 100 }
end

local function get_widgets()
	local widgets = {}
	if not state.config then
		return widgets
	end

	if is_enabled("cpu", state.config.cpu) then
		local max = 100
		if state.config.cpu == "percentage_nproc" then
			max = 100 * math.max(1, state.cores)
		end
		table.insert(widgets, { type = "bar", label = "CPU", value = state.cpu, max = max })
	end

	if is_enabled("memory", state.config.memory) then
		table.insert(widgets, usage_widget("RAM", state.config.memory, state.ram_used, state.ram_total))
	end

	if is_enabled("swap", state.config.swap) and state.swap_total > 0 then
		table.insert(widgets, usage_widget("SWP", state.config.swap, state.swap_used, state.swap_total))
	end

	local d = find_disk(state.disks, state.config.disk_mount or "/")
	if state.config.disk and is_enabled("disk", state.config.disk) and d then
		table.insert(widgets, usage_widget("DSK", state.config.disk, d.used_bytes, d.total_bytes))
	end

	if state.config.network and is_enabled("network", state.config.network) then
		table.insert(
			widgets,
			{
				type = "text",
				label = "NET",
				text = string.format("▼%s/s ▲%s/s", format_bytes(state.net_rx), format_bytes(state.net_tx)),
			}
		)
	end

	if state.config.temperature and is_enabled("temperature", state.config.temperature) then
		local unit = state.config.temperature == "celsius" and "°C" or "°F"
		local value = state.temp and string.format("%.1f", state.temp) or "--"
		table.insert(widgets, { type = "text", label = "TMP", text = value .. unit })
	end

	return widgets
end

function render(monitor)
	if not state.config then
		return ui.flex({ class = "container" })
	end

	local widgets = get_widgets()
	if #widgets == 0 then
		return ui.flex({ class = "container" })
	end

	local children = {}
	local orientation = bar.orientation == "vertical" and "vertical" or "horizontal"

	for i, w in ipairs(widgets) do
		local widget_children = {}

		table.insert(
			widget_children,
			ui.text({
				class = "label",
				text = w.label,
			})
		)

		if w.type == "bar" then
			local percent = math.min(100, math.max(0, w.value / w.max * 100))
			table.insert(
				widget_children,
				ui.progress({
					class = get_progress_class(percent),
					value = percent / 100.0,
					orientation = orientation,
				})
			)
		elseif w.type == "text" then
			table.insert(
				widget_children,
				ui.text({
					class = "value",
					text = w.text,
				})
			)
		end

		table.insert(
			children,
			ui.flex({
				class = "item",
				children = widget_children,
			})
		)
	end

	local node = {
		class = "container",
		on_click = ui.action.call("toggle_popup"),
		children = children,
	}
	if show_popups[get_monitor_key(monitor)] or show_popups["default"] then
		node.popup = ui.popup({
			content = ui.module({ name = "metrics_popup", class = "metrics_popup" }),
			anchor = "bottom",
		})
	end
	return ui.flex(node)
end
