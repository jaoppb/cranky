local option_text = require("options")
local first_day_of_week = "sunday"
local week_numbers = false
local size = "compact"
-- The month paged to, by monitor key. A monitor with no entry shows today's month.
local views = {}
-- The weekday header, built once on first render.
local weekdays_node
-- The last cells built, by monitor key, with the (view, today) they were built for. A render with
-- the same key reuses them: the cells change once a day or when the view pages.
local cell_cache = {}

local month_names = {
	"JANUARY",
	"FEBRUARY",
	"MARCH",
	"APRIL",
	"MAY",
	"JUNE",
	"JULY",
	"AUGUST",
	"SEPTEMBER",
	"OCTOBER",
	"NOVEMBER",
	"DECEMBER",
}

local month_days = { 31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31 }

local function is_leap_year(y)
	return (y % 4 == 0 and y % 100 ~= 0) or (y % 400 == 0)
end

local function get_days_in_month(y, m)
	if m == 2 and is_leap_year(y) then
		return 29
	end
	return month_days[m]
end

-- Sakamoto's algorithm: 0 = Sunday, 1 = Monday, ..., 6 = Saturday
local function day_of_week(y, m, d)
	local t = { 0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4 }
	if m < 3 then
		y = y - 1
	end
	return (y + math.floor(y / 4) - math.floor(y / 100) + math.floor(y / 400) + t[m] + d) % 7
end

-- The option `name` lowercased when it is one of `allowed`; otherwise `kept`, with a warning.
local function choice(options, name, allowed, kept)
	local value = options[name]
	if value == nil then
		return kept
	end
	local lowered = type(value) == "string" and string.lower(value)
	if lowered and allowed[lowered] then
		return lowered
	end
	sys.log.warn(option_text.rejected("calendar", name, value, "valid", kept))
	return kept
end

function init()
	local options = config.module or config.options or {}
	first_day_of_week = choice(options, "first_day_of_week", { sunday = true, monday = true }, first_day_of_week)
	size = choice(options, "size", { compact = true, full = true }, size)
	if type(options.week_numbers) == "boolean" then
		week_numbers = options.week_numbers
	elseif options.week_numbers ~= nil then
		sys.log.warn(option_text.rejected("calendar", "week_numbers", options.week_numbers, "valid", week_numbers))
	end
	weekdays_node = nil
	cell_cache = {}
end

function metadata()
	return {
		subscriptions = { "time" },
		styles = { "card", "parts", "calendar" },
	}
end

local function monitor_key(mon)
	if type(mon) == "string" then
		return mon
	elseif type(mon) == "table" or type(mon) == "userdata" then
		return mon.name or mon.id or tostring(mon)
	end
	return nil
end

-- Today's year, month and day: the latest time signal, else the system's time.
local function today()
	local year, month, day = string.match(sys.format.time("%Y %-m %-d"), "^(%d+) (%d+) (%d+)$")
	return tonumber(year), tonumber(month), tonumber(day)
end

-- The month `key` shows: the one it paged to, else today's.
local function view_of(key, today_year, today_month)
	local view = key and views[key]
	if view then
		return view.year, view.month
	end
	return today_year, today_month
end

local function page(ctx, step)
	local key = monitor_key(ctx.monitor)
	if not key then
		return
	end
	local today_year, today_month = today()
	local year, month = view_of(key, today_year, today_month)
	month = month + step
	if month < 1 then
		month = 12
		year = year - 1
	elseif month > 12 then
		month = 1
		year = year + 1
	end
	views[key] = { year = year, month = month }
end

function prev_month(ctx)
	page(ctx, -1)
end

function next_month(ctx)
	page(ctx, 1)
end

function reset_today(ctx)
	local key = monitor_key(ctx.monitor)
	if key then
		views[key] = nil
	end
end

-- The weekday header: its labels depend only on `first_day_of_week`.
local function weekdays()
	if weekdays_node then
		return weekdays_node
	end
	local labels = (first_day_of_week == "monday")
			and { "MO", "TU", "WE", "TH", "FR", "SA", "SU" }
		or { "SU", "MO", "TU", "WE", "TH", "FR", "SA" }
	local children = {}
	if week_numbers then
		table.insert(children, ui.text({ class = "weekday", text = "" }))
	end
	for _, label in ipairs(labels) do
		table.insert(children, ui.text({ class = "weekday", text = label }))
	end
	weekdays_node = ui.grid({ class = week_numbers and "weekdays weeks" or "weekdays", children = children })
	return weekdays_node
end

-- The ISO 8601 week of the Thursday that is `day` days into the month (view_year, view_month);
-- `day` may fall in the month before or after.
local function iso_week(view_year, view_month, day)
	local ordinal = day
	for month = 1, view_month - 1 do
		ordinal = ordinal + get_days_in_month(view_year, month)
	end
	local year_days = is_leap_year(view_year) and 366 or 365
	if ordinal < 1 then
		ordinal = ordinal + (is_leap_year(view_year - 1) and 366 or 365)
	elseif ordinal > year_days then
		ordinal = ordinal - year_days
	end
	return math.floor((ordinal - 1) / 7) + 1
end

-- `days`, the 42 cells of (view_year, view_month), with each row's week number before it.
local function with_week_numbers(days, view_year, view_month)
	local first_dow = day_of_week(view_year, view_month, 1)
	local monday = first_day_of_week == "monday"
	local leading_count = monday and ((first_dow + 6) % 7) or first_dow
	local thursday = monday and 3 or 4
	local cells = {}
	for row = 0, 5 do
		local week = iso_week(view_year, view_month, row * 7 + thursday - leading_count + 1)
		table.insert(cells, ui.text({ class = "week", text = tostring(week) }))
		for column = 1, 7 do
			table.insert(cells, days[row * 7 + column])
		end
	end
	return cells
end

-- The 42 day cells of the month (view_year, view_month), today highlighted.
local function build_cells(view_year, view_month, today_year, today_month, today_day)
	local first_dow = day_of_week(view_year, view_month, 1)
	local leading_count = (first_day_of_week == "monday") and ((first_dow + 6) % 7) or first_dow

	local prev_m = (view_month == 1) and 12 or (view_month - 1)
	local prev_y = (view_month == 1) and (view_year - 1) or view_year
	local prev_m_days = get_days_in_month(prev_y, prev_m)
	local cur_m_days = get_days_in_month(view_year, view_month)

	local day_children = {}

	-- Leading days (previous month)
	for i = leading_count - 1, 0, -1 do
		table.insert(day_children, ui.text({ class = "day other-month", text = tostring(prev_m_days - i) }))
	end

	-- Current month days
	for d = 1, cur_m_days do
		local is_today = (view_year == today_year and view_month == today_month and d == today_day)
		local class_name = is_today and "day today" or "day"
		table.insert(day_children, ui.text({ class = class_name, text = tostring(d) }))
	end

	-- Trailing days (next month) to fill 42 cells (6 rows x 7 cols)
	for d = 1, 42 - #day_children do
		table.insert(day_children, ui.text({ class = "day other-month", text = tostring(d) }))
	end
	if week_numbers then
		return with_week_numbers(day_children, view_year, view_month)
	end
	return day_children
end

local function cells_of(key, view_year, view_month, today_year, today_month, today_day)
	if not key then
		return build_cells(view_year, view_month, today_year, today_month, today_day)
	end
	local stamp = string.format("%d-%d-%d-%d-%d", view_year, view_month, today_year, today_month, today_day)
	local cached = cell_cache[key]
	if cached and cached.stamp == stamp then
		return cached.cells
	end
	local cells = build_cells(view_year, view_month, today_year, today_month, today_day)
	cell_cache[key] = { stamp = stamp, cells = cells }
	return cells
end

local function chip(class, text, action)
	return ui.text({ class = "chip " .. class, text = text, on_click = ui.action.call(action) })
end

-- The heading band: `title`, which goes back to today, and the chips that page the months.
local function header(title)
	local chips = { chip("nav", "<", "prev_month"), chip("nav", ">", "next_month") }
	if size == "full" then
		table.insert(chips, 2, chip("reset", "today", "reset_today"))
	end
	local label = ui.text({ class = "title", text = title, on_click = ui.action.call("reset_today") })
	return ui.flex({ class = "band header", children = { label, ui.flex({ class = "trailing", children = chips }) } })
end

function render(monitor)
	local today_year, today_month, today_day = today()
	local view_year, view_month = view_of(monitor_key(monitor), today_year, today_month)

	local header_node = header(string.format("%s %d", month_names[view_month], view_year))

	local key = monitor_key(monitor)
	local cells = cells_of(key, view_year, view_month, today_year, today_month, today_day)

	local grid = ui.grid({ class = week_numbers and "grid weeks" or "grid", children = cells })
	return ui.flex({
		class = size == "full" and "root full card banded" or "root card banded",
		children = { header_node, ui.flex({ class = "body", children = { weekdays(), grid } }) },
	})
end
