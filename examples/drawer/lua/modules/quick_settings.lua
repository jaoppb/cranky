-- The drawer's content: a title, a few buttons that run a command, and one that closes the drawer.

function init() end

function metadata()
	return { subscriptions = {}, styles = { "drawer" } }
end

function refresh() end

local function entry(label, command)
	return ui.flex({
		class = "entry",
		on_click = ui.action.exec(command),
		children = { ui.text({ text = label }) },
	})
end

function render(monitor)
	return ui.flex({
		class = "panel",
		children = {
			ui.text({ text = "Quick settings", class = "title" }),
			entry("Mute", "wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle"),
			entry("Volume up", "wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%+"),
			entry("Volume down", "wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%-"),
			entry("Lock", "loginctl lock-session"),
			ui.flex({
				class = "entry close",
				on_click = ui.action.surface("hide", "drawer"),
				children = { ui.text({ text = "Close" }) },
			}),
		},
	})
end
