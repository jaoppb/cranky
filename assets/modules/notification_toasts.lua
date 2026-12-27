-- The newest toasts of the notifications, critical ones first: the root of a surface of its own,
-- which it shows while there is a toast and hides when the last one goes. A click dismisses.
local parts = require("parts")
local option_text = require("options")
local MODULE = "notification_toasts"
local DEFAULT_LIMIT = 5
local DEFAULT_FOLLOW = "arrival"
-- What `follow` takes: when the stack moves to the focused monitor.
local FOLLOWS = { arrival = true, stay = true, focus = true }
local APP_CHARS = 28

local limit = DEFAULT_LIMIT
local follow = DEFAULT_FOLLOW
-- The toasts drawn, and how many more wait for a place.
local toasts = {}
local waiting = 0
-- The toasts of the last refresh, to tell an arrival from a dismissal.
local seen = {}
-- Whether the surface was last asked to show, and the output focused then.
local showing = false
local home = nil

local function warn(name, value, wanted, kept)
	sys.log.warn(option_text.rejected(MODULE, name, value, wanted, kept))
end

function init()
	local options = config.module or config.options or {}
	local wanted_limit = options.limit
	if type(wanted_limit) == "number" and wanted_limit >= 1 and wanted_limit % 1 == 0 then
		limit = math.floor(wanted_limit)
	elseif wanted_limit ~= nil then
		warn("limit", wanted_limit, "a whole number from 1", limit)
	end
	if FOLLOWS[options.follow] then
		follow = options.follow
	elseif options.follow ~= nil then
		warn("follow", options.follow, '"arrival", "stay" or "focus"', follow)
	end
end

function metadata()
	return {
		-- Hyprland is what says which monitor is focused.
		subscriptions = { "notifications", "surfaces", "hyprland" },
		styles = { "card", "parts", "notification_toasts" },
	}
end

-- The entries that show as toasts, critical ones first and each group newest first. Do not
-- disturb leaves only the critical ones.
local function toasts_of(state)
	local critical, others = {}, {}
	for _, item in ipairs(state.items or {}) do
		if item.toast and item.urgency == "critical" then
			critical[#critical + 1] = item
		elseif item.toast and not state.dnd then
			others[#others + 1] = item
		end
	end
	for _, item in ipairs(others) do
		critical[#critical + 1] = item
	end
	return critical
end

-- Whether one of `entries` is new, or was replaced or repeated, since the last refresh.
local function arrivals(entries)
	local arrived = false
	local current = {}
	for _, item in ipairs(entries) do
		local key = item.id .. ":" .. item.time .. ":" .. item.count
		current[key] = true
		arrived = arrived or not seen[key]
	end
	seen = current
	return arrived
end

local function visible_somewhere()
	local outputs = signals.surfaces and signals.surfaces[surface.name]
	for _, entry in pairs(outputs or {}) do
		if entry.visible then
			return true
		end
	end
	return false
end

local function hide()
	sys.surface("hide", surface.name, { monitor = "all" })
end

-- Shows the stack on the focused output only, or on every output while none is focused.
local function show(focused, visible)
	if visible then
		hide()
	end
	sys.surface("show", surface.name)
	showing = true
	home = focused
end

-- Shows, moves or hides the surface for `count` toasts, of which one is new when `arrived`.
local function place(count, arrived)
	local visible = visible_somewhere()
	if count == 0 then
		if showing or visible then
			hide()
		end
		showing = false
		return
	end
	local monitor = sys.monitors.focused()
	local focused = monitor and monitor.name
	local moves = follow == "focus" or (follow == "arrival" and arrived)
	-- A surface someone hid by hand stays hidden until the next arrival.
	if not showing or (arrived and not visible) then
		show(focused, visible)
	elseif visible and moves and focused and focused ~= home then
		show(focused, visible)
	end
end

function refresh()
	local entries = toasts_of(signals.notifications or {})
	local arrived = arrivals(entries)
	toasts = {}
	for index = 1, math.min(#entries, limit) do
		toasts[index] = entries[index]
	end
	waiting = #entries - #toasts
	place(#entries, arrived)
end

-- The hour and minute of `unix` seconds in the local zone.
local function clock(unix)
	local sign, hours, minutes = string.match(sys.format.time("%z"), "^([+-])(%d%d)(%d%d)")
	local offset = 0
	if sign then
		offset = (tonumber(hours) * 60 + tonumber(minutes)) * 60
		if sign == "-" then
			offset = -offset
		end
	end
	local of_day = (math.floor(unix) + offset) % 86400
	return sys.format.pad(of_day // 3600, 2) .. ":" .. sys.format.pad(of_day % 3600 // 60, 2)
end

local function band(item)
	local app = item.app ~= "" and item.app or "notification"
	local title = sys.format.truncate(app, APP_CHARS):upper()
	if item.urgency == "critical" then
		title = "! URGENT · " .. title
	end
	local trailing = { ui.text({ class = "time", text = clock(item.time) }) }
	if item.count > 1 then
		table.insert(trailing, 1, ui.text({ class = "count", text = "x" .. item.count }))
	end
	return parts.band(title, trailing)
end

local function content(item)
	local children = { ui.text({ class = "summary", text = item.summary }) }
	if item.body ~= "" then
		children[#children + 1] = ui.text({ class = "message", text = item.body })
	end
	if item.value then
		children[#children + 1] = ui.progress({ value = item.value / 100 })
	end
	return ui.flex({ class = "body", children = children })
end

local function toast(item)
	local dismiss = ui.action.notifications("dismiss", item.id)
	return ui.flex({
		class = "toast card banded " .. item.urgency,
		key = tostring(item.id),
		on_click = { left = dismiss, right = dismiss },
		children = { band(item), content(item) },
	})
end

function render(monitor)
	local children = {}
	for _, item in ipairs(toasts) do
		children[#children + 1] = toast(item)
	end
	if waiting > 0 then
		children[#children + 1] = ui.flex({
			class = "more",
			children = { ui.text("+" .. waiting .. " more") },
		})
	end
	return ui.flex({ class = "root", children = children })
end
