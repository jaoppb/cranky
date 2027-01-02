-- A slider row of the built-in modules. It declares the `slider` style sheet, and the `card` and `parts` ones come with `parts`.
local parts = require("parts")
local sliders = {}

function sliders.metadata()
	return { styles = { "slider" } }
end

-- A card with `title` and the node `value` in its band, over the nodes `icon` and `slider`.
function sliders.row(title, icon, slider, value)
	local body = ui.flex({ class = "row", children = { icon, slider } })
	return parts.card(parts.band(title, { value }), { body })
end

-- The control of a row: a slider from `min` to 100 at `value`, calling `on_change` with what it
-- is moved to. `state`, such as `"muted"`, is a class added to it.
function sliders.control(value, min, on_change, state)
	local class = state and "slider " .. state or "slider"
	return ui.slider(value, { class = class, min = min, max = 100, step = 1, on_change = on_change })
end

return sliders
