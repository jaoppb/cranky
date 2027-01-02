import "options" as options;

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
    "JANUARY", "FEBRUARY", "MARCH", "APRIL", "MAY", "JUNE",
    "JULY", "AUGUST", "SEPTEMBER", "OCTOBER", "NOVEMBER", "DECEMBER"
];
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
        sys.log.warn(options::rejected("calendar", "first_day_of_week", options["first_day_of_week"], "valid", first_day_of_week));
    }
    let new_size = choice(options, "size", ["compact", "full"]);
    if new_size != () {
        size = new_size;
    } else if "size" in options {
        sys.log.warn(options::rejected("calendar", "size", options["size"], "valid", size));
    }
    if "week_numbers" in options {
        if type_of(options["week_numbers"]) == "bool" {
            week_numbers = options["week_numbers"];
        } else {
            sys.log.warn(options::rejected("calendar", "week_numbers", options["week_numbers"], "valid", week_numbers));
        }
    }
    weekdays_node = ();
    cell_cache = #{};
}

fn metadata() {
    #{
        subscriptions: ["time"],
        styles: ["card", "parts", "calendar"]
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

// The [year, month] `key` shows: the one it paged to, else the month of `now`, today's date.
fn view_of(views, key, now) {
    if key != () && key in views {
        return views[key];
    }
    [now.year, now.month]
}

// The date of the first day of `view` ([year, month]). `sys` is passed in because a script
// function cannot read the module's globals.
fn first_of(sys, view) {
    sys.time.date(#{ year: view[0], month: view[1], day: 1 })
}

// The [year, month] `step` months from `view`.
fn paged(sys, view, step) {
    let shown = sys.time.add(first_of(sys, view), #{ months: step });
    [shown.year, shown.month]
}

fn prev_month(ctx) {
    let key = monitor_key(ctx.monitor);
    if key != () {
        views[key] = paged(sys, view_of(views, key, sys.time.today()), -1);
    }
}

fn next_month(ctx) {
    let key = monitor_key(ctx.monitor);
    if key != () {
        views[key] = paged(sys, view_of(views, key, sys.time.today()), 1);
    }
}

fn reset_today(ctx) {
    let key = monitor_key(ctx.monitor);
    if key != () {
        views.remove(key);
    }
}

// How many days of the month before lead the grid of the month starting on `first`.
fn leading_of(first, first_day) {
    if first_day == "monday" { first.day_of_week - 1 } else { first.day_of_week % 7 }
}

// `days`, the 42 cells of the month starting on `first`, with each row's week number before it:
// the ISO 8601 week of the row's Thursday.
fn with_week_numbers(sys, ui, days, first, first_day) {
    let thursday = if first_day == "monday" { 3 } else { 4 };
    let offset = thursday - leading_of(first, first_day);
    let cells = [];
    for row in range(0, 6) {
        let week = sys.time.add(first, #{ days: row * 7 + offset }).week_of_year;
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
        ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]
    } else {
        ["SU", "MO", "TU", "WE", "TH", "FR", "SA"]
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

// The 42 day cells of the month starting on `first`, today (`now`) highlighted.
fn build_cells(sys, ui, first, now, first_day) {
    let leading_count = leading_of(first, first_day);
    let prev_m_days = sys.time.add(first, #{ months: -1 }).days_in_month;

    let cells = [];
    for i in range(0, leading_count) {
        let day_num = prev_m_days - (leading_count - 1 - i);
        cells.push(ui.text(#{ class: "day other-month", text: `${day_num}` }));
    }
    for d in range(1, first.days_in_month + 1) {
        let is_today = first.year == now.year && first.month == now.month && d == now.day;
        cells.push(ui.text(#{ class: if is_today { "day today" } else { "day" }, text: `${d}` }));
    }
    for td in range(1, 42 - cells.len() + 1) {
        cells.push(ui.text(#{ class: "day other-month", text: `${td}` }));
    }
    cells
}

fn chip(ui, class, text, action) {
    ui.text(#{ class: "chip " + class, text: text, on_click: ui.action.script_call(action) })
}

// The heading band: `title`, which goes back to today, and the chips that page the months.
fn header(ui, title, size) {
    let chips = [chip(ui, "nav", "<", "prev_month"), chip(ui, "nav", ">", "next_month")];
    if size == "full" {
        chips.insert(1, chip(ui, "reset", "today", "reset_today"));
    }
    let label = ui.text(#{ class: "title", text: title, on_click: ui.action.script_call("reset_today") });
    ui.flex(#{ class: "band header", children: [label, ui.flex(#{ class: "trailing", children: chips })] })
}

fn render(monitor) {
    let now = sys.time.today();
    let key = monitor_key(monitor);
    let view = view_of(views, key, now);

    if weekdays_node == () {
        weekdays_node = build_weekdays(ui, first_day_of_week, week_numbers);
    }
    // The cells change once a day or when the view pages, so a render with the same (view, today)
    // for the monitor reuses the last ones. A render with no monitor key builds them fresh.
    let stamp = `${view[0]}-${view[1]}-${now.year}-${now.month}-${now.day}`;
    let cached = key != () && key in cell_cache && cell_cache[key].stamp == stamp;
    let cells = if cached {
        cell_cache[key].cells
    } else {
        let first = first_of(sys, view);
        let days = build_cells(sys, ui, first, now, first_day_of_week);
        if week_numbers { with_week_numbers(sys, ui, days, first, first_day_of_week) } else { days }
    };
    if !cached && key != () {
        cell_cache[key] = #{ stamp: stamp, cells: cells };
    }

    let header_node = header(ui, `${MONTH_NAMES[view[1] - 1]} ${view[0]}`, size);
    let grid = ui.grid(#{ class: if week_numbers { "grid weeks" } else { "grid" }, children: cells });

    ui.flex(#{
        class: if size == "full" { "root full card banded" } else { "root card banded" },
        children: [header_node, ui.flex(#{ class: "body", children: [weekdays_node, grid] })]
    })
}
