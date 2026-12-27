-- When a notification arrived, written by the rules of a `time_format` option: the first rule
-- that matches wins, and the default rules stand after the user's, for what none of them matches.
local when = {}

local DEFAULT = {
	{ days = 0, format = "%H:%M" },
	{ days = 1, format = "yesterday %H:%M" },
	{ format = "%d/%m" },
}
local UNITS = { s = 1, m = 60, h = 3600, d = 86400 }
local KEYS = { under = true, days = true, format = true }

-- The seconds of a duration such as `90m`, or nil for anything else.
local function seconds(text)
	local amount, unit = string.match(tostring(text), "^(%d+)([smhd])$")
	return amount and tonumber(amount) * UNITS[unit]
end

-- The rule `value` states, or nil when it is not one: a key it does not know included.
local function rule_of(value)
	if type(value) ~= "table" or type(value.format) ~= "string" then
		return nil
	end
	for key in pairs(value) do
		if not KEYS[key] then
			return nil
		end
	end
	local days, under = value.days, value.under
	if days ~= nil and not (type(days) == "number" and days >= 0 and days % 1 == 0) then
		return nil
	end
	if under ~= nil and not seconds(under) then
		return nil
	end
	return { format = value.format, days = days, under = under and seconds(under) }
end

-- The rules `value` states, a format or a list of rules, followed by the default ones; and
-- whether every part of it was taken.
function when.rules(value)
	local stated = value
	if type(value) == "string" then
		stated = { { format = value } }
	end
	local rules, taken = {}, value == nil or type(stated) == "table" and #stated > 0
	for _, entry in ipairs(type(stated) == "table" and stated or {}) do
		local rule = rule_of(entry)
		if rule then
			rules[#rules + 1] = rule
		else
			taken = false
		end
	end
	for _, rule in ipairs(DEFAULT) do
		rules[#rules + 1] = rule
	end
	return rules, taken
end

-- The number of the local day of `unix`, counted so that two days differ by their distance.
local function day_number(unix)
	local year, month, day = string.match(sys.format.time("%Y %m %d", unix), "(%d+) (%d+) (%d+)")
	year, month, day = tonumber(year), tonumber(month), tonumber(day)
	if month <= 2 then
		year, month = year - 1, month + 12
	end
	return 365 * year + year // 4 - year // 100 + year // 400 + (153 * (month - 3) + 2) // 5 + day
end

local function age(elapsed)
	if elapsed < 60 then
		return "now"
	elseif elapsed < 3600 then
		return math.floor(elapsed // 60) .. "m"
	elseif elapsed < 86400 then
		return math.floor(elapsed // 3600) .. "h"
	end
	return math.floor(elapsed // 86400) .. "d"
end

-- The text of the instant `unix`, seen at `now` (both in seconds since the Unix epoch).
function when.label(rules, unix, now)
	local elapsed = math.max(0, now - unix)
	local days = day_number(now) - day_number(unix)
	for _, rule in ipairs(rules) do
		if (not rule.under or elapsed < rule.under) and (not rule.days or days <= rule.days) then
			if rule.format == "age" then
				return age(elapsed)
			end
			return sys.format.time(rule.format, unix)
		end
	end
	return ""
end

return when
