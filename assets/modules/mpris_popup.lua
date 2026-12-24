-- The popup of the mpris module: one instance per player, with the seek and volume controls of
-- the player it is given in `options.player`.
local player = nil
local state = nil

-- What a button moves the position by, in seconds, and the volume by, as a fraction.
local SEEK_STEP = 10
local VOLUME_STEP = 0.05

function init()
	local options = config.module or config.options or {}
	player = options.player
end

function metadata()
	return {
		subscriptions = { "mpris" },
		styles = { "mpris_popup" },
	}
end

function refresh()
	local players = signals.mpris and signals.mpris.players or {}
	state = player and players[player] or nil
end

-- The slider of the seek row sets the position to where it was dragged or scrolled to.
function seek_to(ctx)
	sys.mpris.set_position(player, ctx.value)
end

-- The slider of the volume row sets the volume, from 0 to 100, as a fraction.
function volume_to(ctx)
	sys.mpris.set_volume(player, ctx.value / 100)
end

-- `seconds` as m:ss, or h:mm:ss from an hour on; `missing` when there are none.
local function format_time(seconds, missing)
	if seconds == nil then
		return missing
	end
	local total = math.max(0, math.floor(seconds))
	local hours = math.floor(total / 3600)
	local minutes = math.floor((total % 3600) / 60)
	local rest = total % 60
	if hours > 0 then
		return hours .. ":" .. sys.format.pad(minutes, 2) .. ":" .. sys.format.pad(rest, 2)
	end
	return minutes .. ":" .. sys.format.pad(rest, 2)
end

local function button(text, action)
	return ui.text({ class = "button", text = text, on_click = action })
end

local function row_class(enabled)
	return enabled and "row" or "row disabled"
end

local function info_row(p)
	return ui.flex({
		class = "info",
		children = {
			ui.text({ class = "title", text = p.track_name or "Unknown" }),
			ui.text({ class = "artist", text = p.artist or "Unknown" }),
			ui.text({ class = "player", text = p.name or player }),
		},
	})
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

-- The cover left of the track's lines.
local function track_row(p)
	return ui.flex({ class = "track", children = { cover(p.art_url), info_row(p) } })
end

local function seek_row(p)
	local enabled = p.can_seek == true and p.length ~= nil and p.length > 0
	local max = enabled and p.length or 1
	local slider = {
		class = "slider",
		min = 0,
		max = max,
		step = 1,
		on_change = enabled and ui.action.call("seek_to") or nil,
	}
	local back = enabled and ui.action.mpris.seek(player, -SEEK_STEP) or nil
	local forward = enabled and ui.action.mpris.seek(player, SEEK_STEP) or nil
	return ui.flex({
		class = row_class(enabled),
		children = {
			button("-" .. SEEK_STEP .. "s", back),
			ui.text({ class = "time", text = format_time(p.position, "0:00") }),
			ui.slider(math.min(p.position or 0, max), slider),
			ui.text({ class = "time", text = format_time(p.length, "--:--") }),
			button("+" .. SEEK_STEP .. "s", forward),
		},
	})
end

local function transport_row()
	return ui.flex({
		class = "row",
		children = {
			button("󰒮", ui.action.mpris.previous(player)),
			button("󰐊/󰏤", ui.action.mpris.play_pause(player)),
			button("󰒭", ui.action.mpris.next(player)),
		},
	})
end

local function volume_row(p)
	local enabled = p.can_control == true and p.volume ~= nil
	local percent = enabled and math.floor(p.volume * 100 + 0.5) or 0
	local slider = {
		class = "slider",
		min = 0,
		max = 100,
		step = 1,
		on_change = enabled and ui.action.call("volume_to") or nil,
	}
	local down = enabled and ui.action.mpris.step_volume(player, -VOLUME_STEP) or nil
	local up = enabled and ui.action.mpris.step_volume(player, VOLUME_STEP) or nil
	return ui.flex({
		class = row_class(enabled),
		children = {
			button("-", down),
			ui.slider(percent, slider),
			button("+", up),
			ui.text({ class = "value", text = percent .. "%" }),
		},
	})
end

function render(_)
	if not state then
		return ui.flex({ class = "root" })
	end
	return ui.flex({
		class = "root",
		children = { track_row(state), seek_row(state), transport_row(), volume_row(state) },
	})
end
