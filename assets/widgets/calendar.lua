local first_day_of_week = "sunday"
-- The month paged to, by monitor key. A monitor with no entry shows today's month.
local views = {}
-- The weekday header, built once on first render.
local weekdays_node
-- The last cells built, by monitor key, with the (view, today) they were built for. A render with
-- the same key reuses them: the cells change once a day or when the view pages.
local cell_cache = {}

local month_names = {
	"January",
	"February",
	"March",
	"April",
	"May",
	"June",
	"July",
	"August",
	"September",
	"October",
	"November",
	"December",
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

function init()
	local options = config.module or config.options or {}
	if options.first_day_of_week then
		first_day_of_week = string.lower(options.first_day_of_week)
		weekdays_node = nil
		cell_cache = {}
	end
end

function metadata()
	return {
		subscriptions = { "time" },
		styles = { "calendar" },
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
			and { "Mo", "Tu", "We", "Th", "Fr", "Sa", "Su" }
		or { "Su", "Mo", "Tu", "We", "Th", "Fr", "Sa" }
	local children = {}
	for _, label in ipairs(labels) do
		table.insert(children, ui.text({ class = "weekday", text = label }))
	end
	weekdays_node = ui.grid({ class = "weekdays", children = children })
	return weekdays_node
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

function render(monitor)
	local today_year, today_month, today_day = today()
	local view_year, view_month = view_of(monitor_key(monitor), today_year, today_month)

	-- Header with navigation buttons and month/year title
	local header_node = ui.flex({
		class = "header",
		children = {
			ui.text({
				class = "nav-btn",
				text = "<",
				on_click = ui.action.call("prev_month"),
			}),
			ui.text({
				class = "title",
				text = string.format("%s %d", month_names[view_month], view_year),
				on_click = ui.action.call("reset_today"),
			}),
			ui.text({
				class = "nav-btn",
				text = ">",
				on_click = ui.action.call("next_month"),
			}),
		},
	})

	local key = monitor_key(monitor)
	local cells = cells_of(key, view_year, view_month, today_year, today_month, today_day)

	return ui.flex({
		class = "root",
		children = {
			header_node,
			weekdays(),
			ui.grid({
				class = "grid",
				children = cells,
			}),
		},
	})
end
