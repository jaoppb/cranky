-- One notification as the built-in toasts and list draw it, and the options the two share.
local option_text = require("options")
local parts = require("parts")
local when = require("when")

local entry = {}

local DEFAULT_LIMIT = 5
local APP_CHARS = 20
-- How many actions are drawn as buttons; the rest are only counted.
local BUTTONS = 3

-- The `limit` and the `time_format` rules of `options`, and what to warn about them.
function entry.settings(module_name, options)
	local warnings = {}
	local limit = DEFAULT_LIMIT
	local wanted = options.limit
	if type(wanted) == "number" and wanted >= 1 and wanted % 1 == 0 then
		limit = math.floor(wanted)
	elseif wanted ~= nil then
		warnings[#warnings + 1] = option_text.rejected(module_name, "limit", wanted, "a whole number from 1", limit)
	end
	local rules, taken = when.rules(options.time_format)
	if not taken then
		local expected = "a format or a list of rules"
		warnings[#warnings + 1] =
			option_text.rejected(module_name, "time_format", options.time_format, expected, "the default for the rest")
	end
	return { limit = limit, rules = rules, warnings = warnings }
end

-- The action a click on `item` runs, or nothing when its app offered none.
function entry.default_action(item)
	for _, action in ipairs(item.actions) do
		if action.key == "default" then
			return action
		end
	end
end

-- The button that runs `action` of the notification `id`. The spaces of its label do not break,
-- so that it is cut where the button ends and not after a word.
local function button(id, action)
	local label = sys.format.upper(action.label):gsub(" ", "\u{a0}")
	return ui.flex({
		class = "button text action",
		on_click = { left = ui.action.notifications("invoke", id, action.key) },
		children = { ui.text(label) },
	})
end

-- The row of `item`'s actions but the default one, or nothing when none has a label.
local function actions(item)
	local children, more = {}, 0
	for _, action in ipairs(item.actions) do
		if action.key ~= "default" and action.label ~= "" then
			if #children < BUTTONS then
				children[#children + 1] = button(item.id, action)
			else
				more = more + 1
			end
		end
	end
	if more > 0 then
		children[#children + 1] = ui.flex({ class = "button text disabled", children = { ui.text("+" .. more) } })
	end
	if #children > 0 then
		return ui.flex({ class = "actions", children = children })
	end
end

-- The heading band of `item`: the app, how often it came, `time`, and the nodes of `extra`. The
-- app's icon goes before its name when the large picture is taken by the content.
function entry.band(item, time, extra)
	local app = item.app ~= "" and item.app or "notification"
	local title = sys.format.truncate(app, APP_CHARS):upper()
	if item.urgency == "critical" then
		title = "! URGENT · " .. title
	end
	local trailing = { ui.text({ class = "time", text = time }) }
	if item.count > 1 then
		table.insert(trailing, 1, ui.text({ class = "count", text = "x" .. item.count }))
	end
	for _, node in ipairs(extra) do
		trailing[#trailing + 1] = node
	end
	local icon = item.image and item.icon and ui.image({ class = "app-icon", src = item.icon })
	return parts.band(title, trailing, icon)
end

-- The title and the text of `item`, beside its picture when it has one: the content picture,
-- else the app's icon.
local function words(item)
	local lines = { ui.text({ class = "summary", text = item.summary }) }
	if item.body ~= "" then
		lines[#lines + 1] = ui.text({ class = "message", text = item.body })
	end
	local picture = item.image or item.icon
	if not picture then
		return lines
	end
	local image = ui.image({ class = "picture", src = picture })
	local column = ui.flex({ class = "words", children = lines })
	return { ui.flex({ class = "picture-row", children = { image, column } }) }
end

-- The body of `item`: its picture, title and text, its progress and its buttons.
function entry.content(item)
	local children = words(item)
	if item.value then
		children[#children + 1] = ui.progress({ value = item.value / 100 })
	end
	local row = actions(item)
	if row then
		children[#children + 1] = row
	end
	return ui.flex({ class = "body", children = children })
end

return entry
