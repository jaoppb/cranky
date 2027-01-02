-- The shared parts of the built-in modules that are more than a class: the heading band, the
-- card under it and the icon plate. It declares the `card` and `parts` style sheets that draw them.
local parts = {}

function parts.metadata()
	return { styles = { "card", "parts" } }
end

-- A heading band: `title` on the left and, on the right, the nodes of the list `trailing`, when
-- there is one. The node `lead`, when there is one, goes before the title.
function parts.band(title, trailing, lead)
	local heading = ui.text({ class = "title", text = title })
	if lead then
		heading = ui.flex({ class = "lead", children = { lead, heading } })
	end
	local children = { heading }
	if trailing then
		children[2] = ui.flex({ class = "trailing", children = trailing })
	end
	return ui.flex({ class = "band", children = children })
end

-- A card: the band `band` over a body of the nodes of the list `children`.
function parts.card(band, children)
	return ui.flex({ class = "card banded", children = { band, ui.flex({ class = "body", children = children }) } })
end

-- An icon plate holding `glyph`, with the classes `class` adds (`""` for none), and the click
-- action `on_click` when there is one.
function parts.icon_plate(class, glyph, on_click)
	return ui.flex({
		class = class == "" and "icon" or "icon " .. class,
		on_click = on_click and { left = on_click },
		children = { ui.text(glyph) },
	})
end

return parts
