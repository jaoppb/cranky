-- A button that shows and hides a drawer: a bar, most often one with `visible = false`. It is
-- painted pressed while that bar shows on the button's output.
local option_text = require("options")
local DEFAULT_BAR = "drawer"
-- What the button draws with no `icon`: the cog, dark on the accent colour while pressed.
local COG = "embedded:cog.svg"
local PRESSED_COG = "embedded:cog-pressed.svg"

local target = DEFAULT_BAR
local icon = nil
-- Whether `target` names a configured bar.
local known = false
local bars = {}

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
	for _, configured in ipairs(config.bars or {}) do
		if configured == name then
			return true
		end
	end
	return false
end

function init()
	local options = config.module or config.options or {}
	target = text_option(options, "bar", DEFAULT_BAR)
	icon = text_option(options, "icon", nil, "the cog")
	known = is_configured(target)
	if not known then
		sys.log.warn(string.format("drawer_toggle: no bar called %s is configured", target))
	end
end

function metadata()
	return {
		subscriptions = { "bars" },
		styles = { "drawer_toggle" },
	}
end

function refresh()
	bars = signals.bars or {}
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
	local state = bars[target] and bars[target][monitor.name]
	local pressed = state and state.visible
	return ui.flex({
		class = pressed and "toggle pressed" or "toggle",
		on_click = { left = ui.action.bar("toggle", target) },
		children = { face(pressed) },
	})
end
