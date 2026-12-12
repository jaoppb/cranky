-- The button of the top bar that opens and closes the drawer. It shows itself pressed while the
-- drawer is shown, which it learns from the `bars` signal.

function init() end

function metadata()
	return { subscriptions = { "bars" }, styles = { "drawer" } }
end

function refresh() end

function render(monitor)
	local drawer = signals.bars and signals.bars.drawer and signals.bars.drawer[monitor.name]
	local pressed = drawer and drawer.visible
	return ui.flex({
		class = pressed and "toggle pressed" or "toggle",
		on_click = ui.action.bar("toggle", "drawer"),
		children = { ui.text({ text = "󰒓" }) },
	})
end
