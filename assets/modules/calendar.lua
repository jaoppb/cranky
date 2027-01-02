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

-- The month `key` shows: the one it paged to, else the month of `today`.
local function view_of(key, today)
	local view = key and views[key]
	if view then
		return view.year, view.month
	end
	return today.year, today.month
end

local function first_of(year, month)
	return sys.time.date({ year = year, month = month, day = 1 })
end

local function page(ctx, step)
	local key = monitor_key(ctx.monitor)
	if not key then
		return
	end
	local year, month = view_of(key, sys.time.today())
	local shown = sys.time.add(first_of(year, month), { months = step })
	views[key] = { year = shown.year, month = shown.month }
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

-- How many days of the month before lead the grid of the month starting on `first`.
local function leading_of(first)
	if first_day_of_week == "monday" then
		return first.day_of_week - 1
	end
	return first.day_of_week % 7
end

-- `days`, the 42 cells of the month starting on `first`, with each row's week number before it:
-- the ISO 8601 week of the row's Thursday.
local function with_week_numbers(days, first)
	local thursday = first_day_of_week == "monday" and 3 or 4
	local offset = thursday - leading_of(first)
	local cells = {}
	for row = 0, 5 do
		local week = sys.time.add(first, { days = row * 7 + offset }).week_of_year
		table.insert(cells, ui.text({ class = "week", text = tostring(week) }))
		for column = 1, 7 do
			table.insert(cells, days[row * 7 + column])
		end
	end
	return cells
end

-- The 42 day cells of the month (view_year, view_month), `today` highlighted.
local function build_cells(view_year, view_month, today)
	local first = first_of(view_year, view_month)
	local leading_count = leading_of(first)
	local prev_m_days = sys.time.add(first, { months = -1 }).days_in_month

	local day_children = {}

	-- Leading days (previous month)
	for i = leading_count - 1, 0, -1 do
		table.insert(day_children, ui.text({ class = "day other-month", text = tostring(prev_m_days - i) }))
	end

	-- Current month days
	for d = 1, first.days_in_month do
		local is_today = (view_year == today.year and view_month == today.month and d == today.day)
		local class_name = is_today and "day today" or "day"
		table.insert(day_children, ui.text({ class = class_name, text = tostring(d) }))
	end

	-- Trailing days (next month) to fill 42 cells (6 rows x 7 cols)
	for d = 1, 42 - #day_children do
		table.insert(day_children, ui.text({ class = "day other-month", text = tostring(d) }))
	end
	if week_numbers then
		return with_week_numbers(day_children, first)
	end
	return day_children
end

local function cells_of(key, view_year, view_month, today)
	if not key then
		return build_cells(view_year, view_month, today)
	end
	local stamp = string.format("%d-%d-%d-%d-%d", view_year, view_month, today.year, today.month, today.day)
	local cached = cell_cache[key]
	if cached and cached.stamp == stamp then
		return cached.cells
	end
	local cells = build_cells(view_year, view_month, today)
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
	local today = sys.time.today()
	local view_year, view_month = view_of(monitor_key(monitor), today)

	local header_node = header(string.format("%s %d", month_names[view_month], view_year))

	local key = monitor_key(monitor)
	local cells = cells_of(key, view_year, view_month, today)

	local grid = ui.grid({ class = week_numbers and "grid weeks" or "grid", children = cells })
	return ui.flex({
		class = size == "full" and "root full card banded" or "root card banded",
		children = { header_node, ui.flex({ class = "body", children = { weekdays(), grid } }) },
	})
end
