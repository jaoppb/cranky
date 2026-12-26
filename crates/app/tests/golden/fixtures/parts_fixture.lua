-- Every shared part of the built-in modules once, drawn by the golden tests. The Rhai fixture
-- draws the same tree.
local parts = require("parts")
local sliders = require("sliders")

function metadata()
	return { styles = { "card", "parts", "slider", "parts_fixture" } }
end

function ignored() end

local function line(children)
	return ui.flex({ class = "line", children = children })
end

local function text(class, value)
	return ui.text({ class = class, text = value })
end

local function button(class)
	return ui.flex({ class = class, children = { ui.text("󰒭") } })
end

local function word(value)
	return ui.flex({ class = "button text", children = { ui.text(value) } })
end

local function progress(class, value)
	return ui.progress({ class = class, value = value })
end

local function row(state, value)
	local control = sliders.control(45, 0, ui.action.call("ignored"), state)
	return sliders.row("VOLUME", parts.icon_plate(state, "󰕾"), control, text("value", value))
end

function render(monitor)
	local frame = ui.flex({
		class = "frame",
		children = {
			line({ text("label", "CPU"), text("label warning", "CPU"), text("label critical", "CPU"), text("label bone", "DP-1") }),
			line({
				parts.icon_plate("", "󰕾"),
				parts.icon_plate("muted", "󰖁"),
				parts.icon_plate("ok", "󰂄"),
				parts.icon_plate("warning", "󰁻"),
				parts.icon_plate("critical", "󰁺"),
			}),
			line({ button("button"), button("button primary"), button("button disabled"), word("today") }),
			parts.card(parts.band("SYSTEM", { text("chip", "today") }), { ui.text("card content") }),
			row("", "45"),
			row("muted", "off"),
			progress("", 0.45),
			progress("warning", 0.65),
			progress("critical", 0.9),
		},
	})
	-- A root is `:focus` with its monitor, so the frame is not the root.
	return ui.flex({ class = "page", children = { frame, text("module-error", "clock.lua, line 12.") } })
end
