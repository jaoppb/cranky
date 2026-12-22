let first_day_of_week = "sunday";
let week_numbers = false;
let size = "compact";
// The month paged to, by monitor key. A monitor with no entry shows today's month.
let views = #{};
// The weekday header, built once on first render.
let weekdays_node = ();
// The last cells built, by monitor key, with the (view, today) they were built for. A render with
// the same key reuses them: the cells change once a day or when the view pages.
let cell_cache = #{};

const MONTH_NAMES = [
    "January", "February", "March", "April", "May", "June",
    "July", "August", "September", "October", "November", "December"
];
const MONTH_DAYS = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
// Sakamoto's table.
const SAKAMOTO = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];

fn is_leap_year(y) {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

fn get_days_in_month(y, m) {
    if m == 2 && is_leap_year(y) {
        return 29;
    }
    global::MONTH_DAYS[m - 1]
}

// Sakamoto's algorithm: 0 = Sunday, 1 = Monday, ..., 6 = Saturday
fn day_of_week(y, m, d) {
    let adj_y = y;
    if m < 3 {
        adj_y = adj_y - 1;
    }
    (adj_y + adj_y / 4 - adj_y / 100 + adj_y / 400 + global::SAKAMOTO[m - 1] + d) % 7
}

// The warning for the option `name` whose `value` was rejected, so that `kept` stays.
fn rejected(name, value, kept) {
    "calendar: option " + name + " = " + value.to_string() + " is not valid; keeping " + kept.to_string()
}

// The option `name` lowercased when it is one of `allowed`; otherwise `()`.
fn choice(options, name, allowed) {
    if !(name in options) || type_of(options[name]) != "string" {
        return ();
    }
    let lowered = options[name].to_lower();
    if lowered in allowed { lowered } else { () }
}

fn init() {
    let options = if "options" in config { config.options } else if "module" in config { config["module"] } else { config };
    let new_first_day = choice(options, "first_day_of_week", ["sunday", "monday"]);
    if new_first_day != () {
        first_day_of_week = new_first_day;
    } else if "first_day_of_week" in options {
        sys.log.warn(rejected("first_day_of_week", options["first_day_of_week"], first_day_of_week));
    }
    let new_size = choice(options, "size", ["compact", "full"]);
    if new_size != () {
        size = new_size;
    } else if "size" in options {
        sys.log.warn(rejected("size", options["size"], size));
    }
    if "week_numbers" in options {
        if type_of(options["week_numbers"]) == "bool" {
            week_numbers = options["week_numbers"];
        } else {
            sys.log.warn(rejected("week_numbers", options["week_numbers"], week_numbers));
        }
    }
    weekdays_node = ();
    cell_cache = #{};
}

fn metadata() {
    #{
        subscriptions: ["time"],
        styles: ["calendar"]
    }
}

fn monitor_key(mon) {
    if type_of(mon) == "string" {
        mon
    } else if type_of(mon) == "map" && "name" in mon {
        mon.name
    } else if type_of(mon) == "map" && "id" in mon {
        mon.id
    } else {
        ()
    }
}

// Today's [year, month, day]: the latest time signal, else the system's time. `sys` is passed in
// because a script function cannot read the module's globals.
fn today(sys) {
    let parts = sys.format.time("%Y %-m %-d").split(" ");
    [parts[0].parse_int(), parts[1].parse_int(), parts[2].parse_int()]
}

// The [year, month] `key` shows: the one it paged to, else today's.
fn view_of(views, key, now) {
    if key != () && key in views {
        return views[key];
    }
    [now[0], now[1]]
}

// The [year, month] `step` months from `view`.
fn paged(view, step) {
    let year = view[0];
    let month = view[1] + step;
    if month < 1 {
        month = 12;
        year = year - 1;
    } else if month > 12 {
        month = 1;
        year = year + 1;
    }
    [year, month]
}

fn prev_month(ctx) {
    let key = monitor_key(ctx.monitor);
    if key != () {
        views[key] = paged(view_of(views, key, today(sys)), -1);
    }
}

fn next_month(ctx) {
    let key = monitor_key(ctx.monitor);
    if key != () {
        views[key] = paged(view_of(views, key, today(sys)), 1);
    }
}

fn reset_today(ctx) {
    let key = monitor_key(ctx.monitor);
    if key != () {
        views.remove(key);
    }
}

// The ISO 8601 week of the Thursday that is `day` days into the month `view`; `day` may fall in
// the month before or after.
fn iso_week(view, day) {
    let year = view[0];
    let ordinal = day;
    for month in range(1, view[1]) {
        ordinal += get_days_in_month(year, month);
    }
    let year_days = if is_leap_year(year) { 366 } else { 365 };
    if ordinal < 1 {
        ordinal += if is_leap_year(year - 1) { 366 } else { 365 };
    } else if ordinal > year_days {
        ordinal -= year_days;
    }
    (ordinal - 1) / 7 + 1
}

// `days`, the 42 cells of `view`, with each row's week number before it.
fn with_week_numbers(ui, days, view, first_day) {
    let first_dow = day_of_week(view[0], view[1], 1);
    let monday = first_day == "monday";
    let leading_count = if monday { (first_dow + 6) % 7 } else { first_dow };
    let thursday = if monday { 3 } else { 4 };
    let cells = [];
    for row in range(0, 6) {
        let week = iso_week(view, row * 7 + thursday - leading_count + 1);
        cells.push(ui.text(#{ class: "week", text: `${week}` }));
        for column in range(0, 7) {
            cells.push(days[row * 7 + column]);
        }
    }
    cells
}

// The weekday header for a week starting on `first_day`. `ui` is passed in, like `sys` below,
// because a script function cannot read the module's globals.
fn build_weekdays(ui, first_day, week_numbers) {
    let labels = if first_day == "monday" {
        ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
    } else {
        ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"]
    };
    let children = [];
    if week_numbers {
        children.push(ui.text(#{ class: "weekday", text: "" }));
    }
    for label in labels {
        children.push(ui.text(#{ class: "weekday", text: label }));
    }
    let class = if week_numbers { "weekdays weeks" } else { "weekdays" };
    ui.grid(#{ class: class, children: children })
}

// The 42 day cells of `view` ([year, month]), today (`now`) highlighted.
fn build_cells(ui, view, now, first_day) {
    let view_year = view[0];
    let view_month = view[1];
    let first_dow = day_of_week(view_year, view_month, 1);
    let leading_count = first_dow;
    if first_day == "monday" {
        leading_count = (first_dow + 6) % 7;
    }

    let prev = paged(view, -1);
    let prev_m_days = get_days_in_month(prev[0], prev[1]);
    let cur_m_days = get_days_in_month(view_year, view_month);

    let cells = [];
    for i in range(0, leading_count) {
        let day_num = prev_m_days - (leading_count - 1 - i);
        cells.push(ui.text(#{ class: "day other-month", text: `${day_num}` }));
    }
    for d in range(1, cur_m_days + 1) {
        let is_today = view_year == now[0] && view_month == now[1] && d == now[2];
        cells.push(ui.text(#{ class: if is_today { "day today" } else { "day" }, text: `${d}` }));
    }
    for td in range(1, 42 - cells.len() + 1) {
        cells.push(ui.text(#{ class: "day other-month", text: `${td}` }));
    }
    cells
}

fn render(monitor) {
    let now = today(sys);
    let key = monitor_key(monitor);
    let view = view_of(views, key, now);

    if weekdays_node == () {
        weekdays_node = build_weekdays(ui, first_day_of_week, week_numbers);
    }
    // The cells change once a day or when the view pages, so a render with the same (view, today)
    // for the monitor reuses the last ones. A render with no monitor key builds them fresh.
    let stamp = `${view[0]}-${view[1]}-${now[0]}-${now[1]}-${now[2]}`;
    let cached = key != () && key in cell_cache && cell_cache[key].stamp == stamp;
    let cells = if cached {
        cell_cache[key].cells
    } else {
        let days = build_cells(ui, view, now, first_day_of_week);
        if week_numbers { with_week_numbers(ui, days, view, first_day_of_week) } else { days }
    };
    if !cached && key != () {
        cell_cache[key] = #{ stamp: stamp, cells: cells };
    }

    let header_children = [
        ui.text(#{
            class: "nav-btn",
            text: "<",
            on_click: ui.action.script_call("prev_month")
        }),
        ui.text(#{
            class: "title",
            text: `${MONTH_NAMES[view[1] - 1]} ${view[0]}`,
            on_click: ui.action.script_call("reset_today")
        }),
        ui.text(#{
            class: "nav-btn",
            text: ">",
            on_click: ui.action.script_call("next_month")
        })
    ];
    if size == "full" {
        header_children.push(ui.text(#{
            class: "today-btn",
            text: "Today",
            on_click: ui.action.script_call("reset_today")
        }));
    }
    let header_node = ui.flex(#{ class: "header", children: header_children });

    ui.flex(#{
        class: if size == "full" { "root full" } else { "root" },
        children: [
            header_node,
            weekdays_node,
            ui.grid(#{ class: if week_numbers { "grid weeks" } else { "grid" }, children: cells })
        ]
    })
}
