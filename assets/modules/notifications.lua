-- The bar item of the notifications: a bell, how many were not seen, and do not disturb. A left
-- click opens the list in a popup; a right click toggles do not disturb. While the popup is open
-- everything counts as seen.
local parts = require("parts")
local icons = require("icons")

local state = {}

function metadata()
	return {
		subscriptions = { "notifications" },
		styles = { "parts", "notifications" },
	}
end

local function see()
	if sys.popup.any_open() and (state.unread or 0) > 0 then
		sys.notifications.mark_read()
	end
end

function refresh()
	state = signals.notifications or {}
	see()
end

function toggle_popup(ctx)
	sys.popup.toggle(ctx.monitor)
	see()
end

-- What the tooltip says: do not disturb first, then what was not seen.
local function tooltip_line()
	local unread, urgent = state.unread, state.urgent
	local line = unread .. " unread."
	if urgent > 0 then
		line = line .. " " .. (urgent == 1 and "one" or urgent) .. " urgent."
	end
	if state.dnd then
		return unread > 0 and "do not disturb. " .. line or "do not disturb."
	end
	if unread == 0 then
		return sys.format.remark("nothing unread.", "good.")
	end
	return line
end

function render(monitor)
	if not state.available then
		return ui.flex({ class = "container empty" })
	end
	local children = { parts.icon_plate(state.dnd and "muted" or "", icons.notifications(state.dnd)) }
	if state.unread > 0 then
		local mark = state.urgent > 0 and "!" or ""
		children[2] = ui.text({ class = "value", text = mark .. state.unread })
	end
	local node = {
		class = "container",
		on_click = { left = ui.action.call("toggle_popup"), right = ui.action.notifications("toggle_dnd") },
		tooltip = ui.flex({ class = "tooltip", children = { ui.text(tooltip_line()) } }),
		children = children,
	}
	if sys.popup.is_open(monitor) then
		local list = ui.module({ class = "list", name = "notifications_list", instance_id = "popup", options = { host = "popup" } })
		node.popup = ui.popup({ content = ui.flex({ class = "popup frame", children = { list } }), anchor = "bottom" })
	end
	return ui.flex(node)
end
