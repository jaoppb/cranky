-- A button that shows and hides a drawer: a surface, most often one with `visible = false`. It is
-- painted pressed while that surface shows on the button's output.
local option_text = require("options")
local DEFAULT_SURFACE = "drawer"
-- What the button draws with no `icon`: the cog, dark on the accent colour while pressed.
local COG = "embedded:cog.svg"
local PRESSED_COG = "embedded:cog-pressed.svg"

local target = DEFAULT_SURFACE
local icon = nil
-- Whether `target` names a configured surface.
local known = false
local surfaces = {}

-- The first character, not the first byte, which can be half of one: the button holds one glyph.
local function first_character(text)
	return text:sub(1, (utf8.offset(text, 2) or #text + 1) - 1)
end

-- The option `name` when it is a string; otherwise `kept`, with a warning that names it `kept_as`.
local function text_option(options, name, kept, kept_as)
	local value = options[name]
	if value == nil then
		return kept
	end
	if type(value) == "string" then
		return value
	end
	sys.log.warn(option_text.rejected("drawer_toggle", name, value, "a string", kept_as or kept))
	return kept
end

local function is_configured(name)
	for _, configured in ipairs(config.surfaces or {}) do
		if configured == name then
			return true
		end
	end
	return false
end

function init()
	local options = config.module or config.options or {}
	-- `bar` is the deprecated spelling of `surface`, which wins.
	local spelled_bar = text_option(options, "bar", DEFAULT_SURFACE)
	target = text_option(options, "surface", spelled_bar)
	icon = text_option(options, "icon", nil, "the cog")
	known = is_configured(target)
	if not known then
		sys.log.warn(string.format("drawer_toggle: no surface called %s is configured", target))
	end
end

function metadata()
	return {
		subscriptions = { "surfaces" },
		styles = { "drawer_toggle" },
	}
end

function refresh()
	surfaces = signals.surfaces or {}
end

-- The cog, or the glyph of the `icon` option.
local function face(pressed)
	if icon == nil then
		return ui.image({ class = "cog", src = pressed and PRESSED_COG or COG })
	end
	return ui.text({ class = pressed and "glyph pressed" or "glyph", text = first_character(icon) })
end

function render(monitor)
	if not known then
		return ui.flex({ class = "root" })
	end
	local state = surfaces[target] and surfaces[target][monitor.name]
	local pressed = state and state.visible
	return ui.flex({
		class = pressed and "toggle pressed" or "toggle",
		on_click = { left = ui.action.surface("toggle", target) },
		children = { face(pressed) },
	})
end
