local player_map = {}
local player_list = {}
local active_player = nil
-- The bus name each monitor chose, by monitor id; a name that left the bus is ignored.
local selected = {}

function init() end

function metadata()
	return {
		subscriptions = { "mpris" },
		styles = { "mpris" },
	}
end

function refresh()
	if signals.mpris and signals.mpris.players then
		player_map = signals.mpris.players
		active_player = signals.mpris.active_player
		player_list = {}
		for name, _ in pairs(player_map) do
			table.insert(player_list, name)
		end
		table.sort(player_list)
	else
		player_map = {}
		player_list = {}
		active_player = nil
	end
end

-- The bus name `key` shows: its own choice while that player is on the bus, else the player MPRIS
-- reports as active, else the first by bus name.
local function resolve_bus_name(key)
	if #player_list == 0 then
		return nil
	end
	local chosen = key and selected[key]
	if chosen and player_map[chosen] then
		return chosen
	end
	if active_player and player_map[active_player] then
		return active_player
	end
	return player_list[1]
end

-- The bus name `step` places after the one `key` shows, wrapping around the sorted list.
local function stepped_bus_name(key, step)
	local current = resolve_bus_name(key)
	for idx, name in ipairs(player_list) do
		if name == current then
			return player_list[(idx - 1 + step) % #player_list + 1]
		end
	end
	return nil
end

function toggle_popup(ctx)
	sys.popup.toggle(ctx.monitor)
	sys.mpris.watch_position(sys.popup.any_open())
end

-- The popup is already closed by the time this runs; the playback position is polled only while
-- some monitor shows it.
function on_popup_dismiss(_)
	sys.mpris.watch_position(sys.popup.any_open())
end

-- `node`, with the popup of the player `bus_name` when `monitor` has it open.
local function with_popup(node, monitor, bus_name)
	if sys.popup.is_open(monitor) then
		node.popup = ui.popup({
			content = ui.module({
				name = "mpris_popup",
				class = "mpris_popup",
				instance_id = bus_name,
				options = { player = bus_name },
			}),
			anchor = "bottom",
		})
	end
	return ui.flex(node)
end

local function cycle(ctx, step)
	local key = ctx.monitor
	if key == nil or #player_list <= 1 then
		return
	end
	selected[key] = stepped_bus_name(key, step)
end

-- ScriptCall callbacks for player cycling
function cycle_prev(ctx)
	cycle(ctx, -1)
end

function cycle_next(ctx)
	cycle(ctx, 1)
end

local function get_player_display_name(bus)
	local p = player_map[bus]
	return (p and p.name) or bus
end

local function neighbour_player_name(key, step)
	if #player_list <= 1 then
		return nil
	end
	return get_player_display_name(stepped_bus_name(key, step))
end

local function create_button(icon, action, tooltip_text, class_name)
	local ttip = nil
	if tooltip_text then
		ttip = ui.flex({
			class = "tooltip",
			children = {
				ui.text({ text = tooltip_text }),
			},
		})
	end

	return ui.flex({
		class = class_name or "btn",
		on_click = action,
		tooltip = ttip,
		children = {
			ui.text({ text = icon }),
		},
	})
end

function render(monitor)
	local key = monitor.id
	local bus_name = resolve_bus_name(key)
	local p = bus_name and player_map[bus_name]
	if not p then
		return ui.flex({ class = "container" })
	end

	local title = p.track_name or "Unknown"
	local artist = p.artist or ""
	local is_playing = (p.status == "playing")

	local display_text = title
	if artist ~= "" then
		display_text = artist .. " — " .. title
	end

	local info_tooltip = ui.flex({
		class = "tooltip",
		children = {
			ui.text({ class = "title", text = "Title: " .. title }),
			ui.text({ class = "artist", text = "Artist: " .. (artist ~= "" and artist or "Unknown") }),
			ui.text({ class = "status", text = "Status: " .. p.status }),
			ui.text({ class = "player", text = "Player: " .. (p.name or bus_name) }),
		},
	})

	-- A vertical bar has no room for the track: one play/pause icon, the track in its tooltip; a
	-- right click opens the popup
	if bar.orientation == "vertical" then
		return with_popup({
			class = "container",
			children = {
				ui.flex({
					class = "btn-play",
					on_click = {
						left = ui.action.mpris.play_pause(bus_name),
						right = ui.action.call("toggle_popup"),
					},
					tooltip = info_tooltip,
					children = { ui.text({ text = is_playing and "󰏤" or "󰐊" }) },
				}),
			},
		}, monitor, bus_name)
	end

	local children = {}

	-- Player cycling: left arrow
	if #player_list > 1 then
		local prev_name = neighbour_player_name(key, -1)
		table.insert(children, create_button("󰅁", ui.action.call("cycle_prev"), prev_name, "btn-cycle"))
	end

	-- Prev Track button
	table.insert(
		children,
		create_button("󰒮", ui.action.mpris.previous(bus_name), "Previous Track", "btn-prev")
	)

	-- Play/Pause button
	local status_icon = is_playing and "󰏤" or "󰐊"
	table.insert(
		children,
		create_button(
			status_icon,
			ui.action.mpris.play_pause(bus_name),
			is_playing and "Pause" or "Play",
			"btn-play"
		)
	)

	-- Next Track button
	table.insert(
		children,
		create_button("󰒭", ui.action.mpris.next(bus_name), "Next Track", "btn-next")
	)

	-- Player cycling: right arrow
	if #player_list > 1 then
		local nxt = neighbour_player_name(key, 1)
		table.insert(children, create_button("󰅂", ui.action.call("cycle_next"), nxt, "btn-cycle"))
	end

	local max_width = 30
	local truncated_text = display_text
	-- Count and cut by character, as Rhai does: a byte cut can split a multibyte character.
	local text_length = utf8.len(display_text)
	if text_length and text_length > max_width then
		local cut = utf8.offset(display_text, max_width - 2) - 1
		truncated_text = display_text:sub(1, cut) .. "..."
	end

	-- Track info
	table.insert(
		children,
		ui.flex({
			class = "track-info",
			on_click = ui.action.call("toggle_popup"),
			tooltip = info_tooltip,
			children = {
				ui.text({ text = truncated_text }),
			},
		})
	)

	return with_popup({
		class = "container",
		children = children,
	}, monitor, bus_name)
end
