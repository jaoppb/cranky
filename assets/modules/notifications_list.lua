-- The list of notifications, the newest first, with do not disturb and clear-all above it: a
-- module of its own, so that a popup and a drawer can both embed it. What it shows on a surface
-- counts as seen; in the popup of `notifications` that module sees to it.
local entry = require("entry")
local when = require("when")
local parts = require("parts")
local MODULE = "notifications_list"
local CLOSE = "󰅖"

local settings = nil
local host = nil
local state = {}
local now = 0

function init()
	local options = config.module or config.options or {}
	host = options.host
	settings = entry.settings(MODULE, options)
	for _, warning in ipairs(settings.warnings) do
		sys.log.warn(warning)
	end
end

function metadata()
	local subscriptions = { "notifications", "time" }
	if host ~= "popup" then
		subscriptions[#subscriptions + 1] = "surfaces"
	end
	return { subscriptions = subscriptions, styles = { "card", "parts", "notifications_list" } }
end

local function on_screen()
	local outputs = host ~= "popup" and signals.surfaces and signals.surfaces[surface.name]
	for _, output in pairs(outputs or {}) do
		if output.visible then
			return true
		end
	end
	return false
end

function refresh()
	state = signals.notifications or {}
	now = signals.time and signals.time.unix or 0
	if (state.unread or 0) > 0 and on_screen() then
		sys.notifications.mark_read()
	end
end

local function header()
	local dnd = ui.text({
		class = state.dnd and "chip on" or "chip",
		text = state.dnd and "DND ON" or "DND",
		on_click = { left = ui.action.notifications("toggle_dnd") },
	})
	local empty = #state.items == 0
	local clear = ui.text({
		class = empty and "chip off" or "chip",
		text = "CLEAR",
		on_click = not empty and { left = ui.action.notifications("clear") } or nil,
	})
	return parts.band("NOTIFICATIONS", { dnd, clear })
end

local function card(item)
	local dismiss = ui.action.notifications("dismiss", item.id)
	local close = ui.text({ class = "chip close", text = CLOSE, on_click = { left = dismiss } })
	local run = entry.default_action(item) and ui.action.notifications("invoke", item.id)
	return ui.flex({
		class = "entry " .. item.urgency .. (run and " actionable" or ""),
		key = tostring(item.id),
		on_click = { left = run, right = dismiss },
		children = { entry.band(item, when.label(settings.rules, item.time, now), { close }), entry.content(item) },
	})
end

-- A row of one line under the entries, keyed like them; an entry's key is a number, never a class.
local function line(class, text)
	return ui.flex({ class = class, key = class, children = { ui.text(text) } })
end

function render(monitor)
	if not state.available then
		return ui.flex({ class = "root empty" })
	end
	local rows = {}
	for index = 1, math.min(#state.items, settings.limit) do
		rows[#rows + 1] = card(state.items[index])
	end
	if #state.items == 0 then
		rows[#rows + 1] = line("nothing", sys.format.remark("no notifications.", "good."))
	elseif #state.items > settings.limit then
		rows[#rows + 1] = line("more", "+" .. (#state.items - settings.limit) .. " more")
	end
	return ui.flex({ class = "root", children = { header(), ui.flex({ class = "rows", children = rows }) } })
end
