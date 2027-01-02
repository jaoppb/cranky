//! `sys.time` writes the same dates, and fails the same way, from a Lua and from a Rhai script.
use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_module_runtime::ports::{AnyModulePort, ScriptArgs, ScriptCtx};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{FunctionName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::VNodeKind;
use cranky_time::LocalTime;

/// 2027-01-02 12:00:00 UTC.
const NOW: i64 = 1_798_891_200;

/// The Lua script of every case: `render` writes the dates of its calls, one to a line.
const LUA: &str = r#"
function metadata() return { subscriptions = { "time" } } end
local function show(d)
    return string.format("%d-%d-%d %d %d %d %d %s %d %d", d.year, d.month, d.day, d.day_of_week,
        d.day_of_year, d.days_in_month, d.days_in_year, tostring(d.in_leap_year), d.week_of_year,
        d.year_of_week)
end
function render(monitor)
    local today = sys.time.today()
    local leap = sys.time.date({ year = 2028, month = 2.0, day = 29, hour = "ignored" })
    local end_of_january = sys.time.date({ year = 2027, month = 1, day = 31 })
    local lines = {
        show(today),
        show(leap),
        show(sys.time.date({ year = 2027, month = 1, day = 3 })),
        show(sys.time.date(signals.time)),
        show(sys.time.date(0)),
        show(sys.time.date(86400.0)),
        show(sys.time.add(end_of_january, { months = 1 })),
        show(sys.time.add(end_of_january, { months = 1, days = 1 })),
        show(sys.time.add(leap, { years = 1 })),
        show(sys.time.add(today, { weeks = -1, days = -2.0 })),
        show(sys.time.add(today, {})),
        tostring(sys.time.days_between(today, leap)),
        tostring(sys.time.days_between(leap, today)),
    }
    return ui.text({ text = table.concat(lines, "\n") })
end
local function day(year, month, of_month) return { year = year, month = month, day = of_month } end
function bad_month(ctx) sys.time.date(day(2027, 13, 1)) end
function bad_day(ctx) sys.time.date(day(2027, 4, 31)) end
function bad_year(ctx) sys.time.date(day(10000, 1, 1)) end
function bad_field(ctx) sys.time.date({ year = 2027, month = "1", day = 1 }) end
function missing_field(ctx) sys.time.date({ year = 2027, month = 1 }) end
function bad_value(ctx) sys.time.date("2027-01-02") end
function bad_instant(ctx) sys.time.date(1e18) end
function bad_date(ctx) sys.time.add(0, { days = 1 }) end
function bad_key(ctx) sys.time.add(day(2027, 1, 1), { day = 1 }) end
function bad_amount(ctx) sys.time.add(day(2027, 1, 1), { days = 1.5 }) end
function bad_result(ctx) sys.time.add(day(9999, 12, 31), { days = 1 }) end
function bad_to(ctx) sys.time.days_between(day(2027, 1, 1), true) end
"#;

/// The Rhai script of every case, the same as `LUA`.
const RHAI: &str = r#"
fn metadata() { #{ subscriptions: ["time"] } }
fn show(d) {
    `${d.year}-${d.month}-${d.day} ${d.day_of_week} ${d.day_of_year} ${d.days_in_month} ${d.days_in_year} ${d.in_leap_year} ${d.week_of_year} ${d.year_of_week}`
}
fn render(monitor) {
    let today = sys.time.today();
    let leap = sys.time.date(#{ year: 2028, month: 2.0, day: 29, hour: "ignored" });
    let end_of_january = sys.time.date(#{ year: 2027, month: 1, day: 31 });
    let lines = [
        show(today),
        show(leap),
        show(sys.time.date(#{ year: 2027, month: 1, day: 3 })),
        show(sys.time.date(signals.time)),
        show(sys.time.date(0)),
        show(sys.time.date(86400.0)),
        show(sys.time.add(end_of_january, #{ months: 1 })),
        show(sys.time.add(end_of_january, #{ months: 1, days: 1 })),
        show(sys.time.add(leap, #{ years: 1 })),
        show(sys.time.add(today, #{ weeks: -1, days: -2.0 })),
        show(sys.time.add(today, #{})),
        sys.time.days_between(today, leap).to_string(),
        sys.time.days_between(leap, today).to_string(),
    ];
    let joined = lines[0];
    for line in lines.extract(1) { joined += "\n" + line; }
    ui.text(#{ text: joined })
}
fn day(year, month, of_month) { #{ year: year, month: month, day: of_month } }
fn bad_month(ctx) { sys.time.date(day(2027, 13, 1)); }
fn bad_day(ctx) { sys.time.date(day(2027, 4, 31)); }
fn bad_year(ctx) { sys.time.date(day(10000, 1, 1)); }
fn bad_field(ctx) { sys.time.date(#{ year: 2027, month: "1", day: 1 }); }
fn missing_field(ctx) { sys.time.date(#{ year: 2027, month: 1 }); }
fn bad_value(ctx) { sys.time.date("2027-01-02"); }
fn bad_instant(ctx) { sys.time.date(1e18); }
fn bad_date(ctx) { sys.time.add(0, #{ days: 1 }); }
fn bad_key(ctx) { sys.time.add(day(2027, 1, 1), #{ day: 1 }); }
fn bad_amount(ctx) { sys.time.add(day(2027, 1, 1), #{ days: 1.5 }); }
fn bad_result(ctx) { sys.time.add(day(9999, 12, 31), #{ days: 1 }); }
fn bad_to(ctx) { sys.time.days_between(day(2027, 1, 1), true); }
"#;

/// What both engines write, in the order of the lines of `render`.
const LINES: [&str; 13] = [
    "2027-1-2 6 2 31 365 false 53 2026",
    "2028-2-29 2 60 29 366 true 9 2028",
    "2027-1-3 7 3 31 365 false 53 2026",
    "2027-1-2 6 2 31 365 false 53 2026",
    "1970-1-1 4 1 31 365 false 1 1970",
    "1970-1-2 5 2 31 365 false 1 1970",
    "2027-2-28 7 59 28 365 false 8 2027",
    "2027-3-1 1 60 31 365 false 9 2027",
    "2029-2-28 3 59 28 365 false 9 2029",
    "2026-12-24 4 358 31 365 false 52 2026",
    "2027-1-2 6 2 31 365 false 53 2026",
    "423",
    "-423",
];

/// A Lua and a Rhai module running `LUA` and `RHAI`, both initialized and given [`NOW`].
fn modules() -> Vec<Box<dyn AnyModulePort>> {
    let lua = crate::adapters::lua::LuaModule::new("date".into(), LUA.into());
    let rhai = crate::adapters::rhai::RhaiModule::new("date".into(), RHAI).unwrap();
    let mut modules: Vec<Box<dyn AnyModulePort>> = vec![Box::new(lua), Box::new(rhai)];
    let config = ModuleConfig::new("date".into(), ModuleOptions::default());
    let hub = SignalHub::new(Config::default());
    hub.time_tx().send_replace(LocalTime::utc(NOW));
    for module in &mut modules {
        module
            .init_in_main_bar(&config, &Config::default())
            .unwrap();
        module.refresh(&hub, &[SignalKind::Time]);
    }
    modules
}

/// The message of the error calling `function` on `module` raises.
fn failure(module: &mut dyn AnyModulePort, function: &str) -> String {
    let monitor = MonitorId::new("DP-1");
    let args = ScriptArgs::new(ScriptCtx::click(Some(&monitor)), &[]);
    module
        .call_function_with_args(&FunctionName::new(function), &args)
        .unwrap_err()
        .to_string()
}

#[test]
fn test_both_engines_write_the_same_dates() {
    for module in modules() {
        let node = module.render_on(&MonitorId::new("DP-1"));
        let VNodeKind::Text { text } = node.kind() else {
            panic!("Expected a text node, got {node:?}");
        };
        assert_eq!(text.as_str().lines().collect::<Vec<_>>(), LINES);
    }
}

/// The script function of each refused call, and what its error says after `sys.time.`.
const REFUSED: &[(&str, &str)] = &[
    ("bad_month", "date: expected value.month to be from 1 to 12"),
    ("bad_day", "date: expected value.day to be from 1 to 30"),
    ("bad_year", "date: expected value.year to be from 1 to 9999"),
    (
        "bad_field",
        "date: expected value.month to be a whole number",
    ),
    (
        "missing_field",
        "date: expected value.day to be a whole number",
    ),
    (
        "bad_value",
        "date: expected value to be a table of year, month and day or a whole number of Unix seconds",
    ),
    (
        "bad_instant",
        "date: expected value to be an instant from year 1 to year 9999",
    ),
    (
        "bad_date",
        "add: expected date to be a table of year, month and day",
    ),
    (
        "bad_key",
        "add: expected duration to be a table of years, months, weeks and days and no other key",
    ),
    (
        "bad_amount",
        "add: expected duration.days to be a whole number",
    ),
    (
        "bad_result",
        "add: expected the result to be from year 1 to year 9999",
    ),
    (
        "bad_to",
        "days_between: expected to to be a table of year, month and day",
    ),
];

#[test]
fn test_both_engines_refuse_a_bad_value_with_the_same_message() {
    for mut module in modules() {
        for (function, message) in REFUSED {
            let raised = failure(module.as_mut(), function);
            let expected = format!("sys.time.{message}");
            assert!(raised.contains(&expected), "{function}: {raised}");
        }
    }
}
