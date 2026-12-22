-- The quick-actions panel, the root of a drawer bar: a column of the sections the `sections`
-- option lists. A section whose source is missing (no player, no audio output, no backlight on
-- this output) is left out of the tree.
local DEFAULT_SECTIONS = { "media", "volume", "brightness", "system", "calendar" }
-- The signal each section that can hide needs; the others show always.
local SECTION_SIGNALS = { media = "mpris", volume = "audio", brightness = "brightness" }
-- Names the embeds, so their call options hold whatever the bar configures for these modules.
local INSTANCE = "quick_actions"
-- One icon for the dim, the middle and the bright third of the backlight.
local BRIGHTNESS_ICONS = { "󰃞", "󰃟", "󰃠" }

local sections = DEFAULT_SECTIONS
local players = {}
local audio = nil
local brightness = {}

local function warn(message)
	sys.log.warn("quick_actions: " .. message)
end

local function is_known(name)
	for _, known in ipairs(DEFAULT_SECTIONS) do
		if known == name then
			return true
		end
	end
	return false
end

local function is_list(value)
	return type(value) == "table" and (next(value) == nil or value[1] ~= nil)
end

-- The known names of `value`, each once, in order; the default ones when it is not a list.
local function parse_sections(value)
	if value == nil then
		return DEFAULT_SECTIONS
	end
	if not is_list(value) then
		warn("option sections is not a list; showing the default sections")
		return DEFAULT_SECTIONS
	end
	local parsed, seen = {}, {}
	for _, name in ipairs(value) do
		if not is_known(name) then
			warn("skipping the unknown section " .. tostring(name))
		elseif seen[name] then
			warn("skipping the repeated section " .. name)
		else
			seen[name] = true
			parsed[#parsed + 1] = name
		end
	end
	return parsed
end

function init()
	local options = config.module or config.options or {}
	sections = parse_sections(options.sections)
end

function metadata()
	local subscriptions = {}
	for _, name in ipairs(sections) do
		subscriptions[#subscriptions + 1] = SECTION_SIGNALS[name]
	end
	return {
		subscriptions = subscriptions,
		styles = { "quick_actions" },
	}
end

function refresh()
	players = signals.mpris and signals.mpris.players or {}
	audio = signals.audio
	brightness = signals.brightness or {}
end

function mute_clicked()
	sys.audio.toggle_mute("sink")
end

function volume_changed(ctx)
	sys.audio.set_volume("sink", ctx.value)
end

function brightness_changed(ctx, output)
	sys.brightness.set(output, ctx.value)
end

local function embed(name, options)
	return ui.module({ name = name, instance_id = INSTANCE, options = options })
end

local function card(class, children)
	return ui.flex({ class = class, children = children })
end

-- An icon, a slider and the value as text.
local function slider_row(icon, slider, value)
	return card("card row", { icon, slider, value })
end

local function slider(value, min, on_change)
	return ui.slider(value, { class = "slider", min = min, max = 100, step = 1, on_change = on_change })
end

local function volume_icon(sink)
	if sink.muted then
		return "󰖁"
	end
	local level = math.min(sink.volume, 100)
	if level <= 33 then
		return "󰕿"
	elseif level <= 66 then
		return "󰖀"
	end
	return "󰕾"
end

local builders = {}

function builders.media()
	if next(players) == nil then
		return nil
	end
	return card("card", { embed("mpris_card") })
end

function builders.volume()
	local sink = audio and audio.available and audio.sink
	if not sink then
		return nil
	end
	local muted = sink.muted and " muted" or ""
	return slider_row(
		ui.text({ class = "icon" .. muted, text = volume_icon(sink), on_click = { left = ui.action.call("mute_clicked") } }),
		slider(math.min(sink.volume, 100), 0, ui.action.call("volume_changed")),
		ui.text({ class = "value" .. muted, text = sink.volume .. "%" })
	)
end

function builders.brightness(monitor)
	local info = brightness[monitor.id]
	if not info then
		return nil
	end
	local index = math.min(3, math.floor(info.percent * 3 / 100) + 1)
	return slider_row(
		ui.text({ class = "icon", text = BRIGHTNESS_ICONS[index] }),
		slider(info.percent, 1, ui.action.call("brightness_changed", monitor.id)),
		ui.text({ class = "value", text = info.percent .. "%" })
	)
end

function builders.system()
	return card("frame", { embed("metrics_card") })
end

function builders.calendar()
	return card("frame", { embed("calendar", { size = "full" }) })
end

function render(monitor)
	local children = {}
	for _, name in ipairs(sections) do
		local section = builders[name](monitor)
		if section then
			children[#children + 1] = section
		end
	end
	return ui.flex({ class = "root", children = children })
end
