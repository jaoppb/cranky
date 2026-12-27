-- The media card of one player, for a panel that embeds it with `ui.module`: a `NOW PLAYING` band
-- over the cover, the track with its transport, and the progress. It picks the player itself and polls the position while its surface shows.
local parts = require("parts")
local player_map = {}
local player_list = {}
local active_player = nil
-- The bus name each monitor chose, by monitor id; a name that left the bus is ignored.
local selected = {}

local MAX_TEXT = 30

function init() end

function metadata()
	return {
		subscriptions = { "mpris", "surfaces" },
		styles = { "card", "parts", "slider", "mpris_card" },
	}
end

-- Whether the surface holding the card shows on some output; while the surfaces are unknown, whether
-- there is a player.
local function watch_wanted()
	local outputs = signals.surfaces and signals.surfaces[surface.name]
	if not outputs then
		return #player_list > 0
	end
	for _, entry in pairs(outputs) do
		if entry.visible then
			return true
		end
	end
	return false
end

function refresh()
	player_map = signals.mpris and signals.mpris.players or {}
	active_player = signals.mpris and signals.mpris.active_player
	player_list = {}
	for name, _ in pairs(player_map) do
		table.insert(player_list, name)
	end
	table.sort(player_list)
	sys.mpris.watch_position(watch_wanted())
end

-- The bus name `key` shows: its own choice while that player is on the bus, else the player MPRIS
-- reports as active, else the first by bus name.
local function resolve_bus_name(key)
	local chosen = key and selected[key]
	if chosen and player_map[chosen] then
		return chosen
	end
	if active_player and player_map[active_player] then
		return active_player
	end
	return player_list[1]
end

-- Moves the choice of the monitor of `ctx` `step` places along the sorted list, wrapping around.
local function cycle(ctx, step)
	local key = ctx.monitor
	if key == nil then
		return
	end
	local current = resolve_bus_name(key)
	for idx, name in ipairs(player_list) do
		if name == current then
			selected[key] = player_list[(idx - 1 + step) % #player_list + 1]
		end
	end
end

function cycle_prev(ctx)
	cycle(ctx, -1)
end

function cycle_next(ctx)
	cycle(ctx, 1)
end

-- The slider sets the position on release and on a scroll, not while it is dragged.
function seek_to(ctx, bus_name)
	if ctx.phase ~= "drag" then
		sys.mpris.set_position(bus_name, ctx.value)
	end
end

-- `seconds` as m:ss, or h:mm:ss from an hour on; `0:00` when there are none.
local function format_time(seconds)
	local total = math.max(0, math.floor(seconds or 0))
	local hours = math.floor(total / 3600)
	local minutes = math.floor((total % 3600) / 60)
	local rest = total % 60
	if hours > 0 then
		return hours .. ":" .. sys.format.pad(minutes, 2) .. ":" .. sys.format.pad(rest, 2)
	end
	return minutes .. ":" .. sys.format.pad(rest, 2)
end

local function line(class, text)
	return ui.text({ class = class, text = sys.format.truncate(text, MAX_TEXT) })
end

-- The cover, or a music glyph in its place while there is no picture to show.
local function cover(art_url)
	local placeholder = ui.flex({
		class = "cover placeholder",
		children = { ui.text({ class = "glyph", text = "󰎇" }) },
	})
	if not art_url then
		return placeholder
	end
	return ui.image({ class = "cover", src = art_url, fallback = placeholder })
end

-- A button around `icon` that does `action`, inert unless `enabled`; `look` is one more class.
local function button(icon, action, enabled, look)
	local class = look and "button " .. look or "button"
	return ui.flex({
		class = enabled and class or class .. " disabled",
		on_click = enabled and { left = action } or nil,
		children = { ui.text({ class = "glyph", text = icon }) },
	})
end

local function transport_row(p, bus_name)
	local glyph = p.status == "playing" and "󰏤" or "󰐊"
	local children = {
		button("󰒮", ui.action.mpris.previous(bus_name), p.can_go_previous == true),
		button(glyph, ui.action.mpris.play_pause(bus_name), true, "primary"),
		button("󰒭", ui.action.mpris.next(bus_name), p.can_go_next == true),
	}
	if #player_list > 1 then
		table.insert(children, 1, button("󰅁", ui.action.call("cycle_prev"), true, "cycle"))
		table.insert(children, button("󰅂", ui.action.call("cycle_next"), true, "cycle"))
	end
	return ui.flex({ class = "transport", children = children })
end

local function track_row(p, bus_name)
	local names = ui.flex({
		class = "names",
		children = {
			line("title", p.track_name or "unknown track"),
			line("artist", p.artist or "unknown artist"),
		},
	})
	local info = ui.flex({ class = "info", children = { names, transport_row(p, bus_name) } })
	return ui.flex({ class = "track", children = { cover(p.art_url), info } })
end

-- The elapsed time, then the slider and the length when the player can seek in the track.
local function progress_row(p, bus_name)
	local children = { ui.text({ class = "time", text = format_time(p.position) }) }
	if p.can_seek == true and p.length ~= nil and p.length > 0 then
		children[2] = ui.slider(math.min(p.position or 0, p.length), {
			class = "slider",
			min = 0,
			max = p.length,
			step = 1,
			on_change = ui.action.call("seek_to", bus_name),
		})
		children[3] = ui.text({ class = "time", text = format_time(p.length) })
	end
	return ui.flex({ class = "seek", children = children })
end

function render(monitor)
	local bus_name = resolve_bus_name(monitor.id)
	local p = bus_name and player_map[bus_name]
	if not p then
		return ui.flex({ class = "root" })
	end
	local band = parts.band("NOW PLAYING", { line("player", p.name or bus_name) })
	local body = ui.flex({ class = "body", children = { track_row(p, bus_name), progress_row(p, bus_name) } })
	return ui.flex({ class = "root card banded", children = { band, body } })
end
