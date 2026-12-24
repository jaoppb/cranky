-- A slider row of the built-in modules. The `card` and `slider` style sheets draw it.
local sliders = {}

-- A card holding an icon, a slider and the value as text, each a node the caller built.
function sliders.slider_row(icon, slider, value)
	return ui.flex({ class = "card row", children = { icon, slider, value } })
end

-- A slider from `min` to 100 at `value`, calling `on_change` with what it is moved to.
function sliders.slider(value, min, on_change)
	return ui.slider(value, { class = "slider", min = min, max = 100, step = 1, on_change = on_change })
end

return sliders
