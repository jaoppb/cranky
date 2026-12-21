//! Tests of the built-in calendar widget, each one run against both the Lua and the Rhai script
//! so the two stay mirrored.

use super::tests::{get_test_env, init_builtin, refresh_time, render_on};
use super::*;
use cranky_module_runtime::ports::{ScriptArgs, ScriptCtx};
use cranky_primitives::{BarName, FunctionName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::styling_bridge::StylePass;
use cranky_render::vdom::domain::{NodeTag, VNode};
use cranky_test_utils::TestHome;

/// Adds every class of `tree`, of everything under it and of its tooltip to `classes`.
pub(super) fn collect_classes(tree: &VNode, classes: &mut std::collections::BTreeSet<String>) {
    for class in tree.class_names().into_iter().flatten() {
        classes.insert(class.as_str().to_string());
    }
    for child in tree.children().iter().chain(tree.tooltip()) {
        collect_classes(child, classes);
    }
}

/// Whether `css` has a rule whose selector list names `selector` as a class, bare or with a
/// pseudo-class.
pub(super) fn has_rule(css: &str, selector: &str) -> bool {
    let mut bare = String::new();
    for (index, part) in css.split("/*").enumerate() {
        match (index, part.split_once("*/")) {
            (0, _) => bare.push_str(part),
            (_, Some((_, after))) => bare.push_str(after),
            (_, None) => {}
        }
    }
    bare.split('}')
        .filter_map(|rule| rule.split_once('{'))
        .flat_map(|(selectors, _)| selectors.split(','))
        .any(|candidate| {
            let candidate = candidate.trim();
            candidate == selector
                || candidate
                    .strip_prefix(selector)
                    .is_some_and(|rest| rest.starts_with(':'))
        })
}

/// Every class the calendar emits is targeted by the calendar sheet or the base one, so no class
/// name is a hook that does not exist.
#[test]
fn test_every_class_the_calendar_emits_is_targeted_by_a_built_in_sheet() {
    let css = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/styles/calendar.css"
    ));
    let base = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/styles/base.css"
    ));
    let env = get_test_env();
    for engine_name in ["lua", "rhai"] {
        let mut module = init_builtin(&env, ("calendar", engine_name), ModuleOptions::default());
        refresh_time(module.as_mut(), 1_788_264_000);
        let mut classes = std::collections::BTreeSet::new();
        collect_classes(&render_on(module.as_ref(), "DP-1"), &mut classes);
        assert!(classes.contains("nav-btn"), "{engine_name}: {classes:?}");
        assert!(!classes.contains("btn"), "{engine_name}: {classes:?}");
        for class in &classes {
            let selector = format!(".{class}");
            assert!(
                has_rule(css, &selector) || has_rule(base, &selector),
                "{engine_name}: no built-in sheet targets {selector}"
            );
        }
    }
}

#[test]
fn test_find_module_calendar_lua_and_rhai() {
    let env = get_test_env();

    for engine_name in ["lua", "rhai"] {
        let mut cal_mod = init_builtin(&env, ("calendar", engine_name), ModuleOptions::default());
        // 2026-09-01T12:00:00Z
        refresh_time(cal_mod.as_mut(), 1_788_264_000);

        assert_calendar_shape(&render_on(cal_mod.as_ref(), "DP-1"), engine_name);
        assert_calendar_navigates(cal_mod.as_mut());
    }
}

/// Checks the calendar `root` rendered with `engine_name`: a flex of a header (prev, title,
/// next), a seven-item weekday grid and a 42-cell day grid.
fn assert_calendar_shape(root: &VNode, engine_name: &str) {
    assert_eq!(
        root.tag(),
        NodeTag::Flex,
        "Root should be Flex for {engine_name}"
    );
    assert_eq!(
        root.children().len(),
        3,
        "Root should have 3 children (Header, Weekdays, Grid) for {engine_name}"
    );

    let header = &root.children()[0];
    assert_eq!(header.children().len(), 3, "Header has prev, title, next");

    assert_calendar_grids(root, engine_name);
}

/// Checks the weekday and day grids of the calendar `root` rendered with `engine_name`.
fn assert_calendar_grids(root: &VNode, engine_name: &str) {
    let weekdays = &root.children()[1];
    assert_eq!(
        weekdays.tag(),
        NodeTag::Grid,
        "Weekdays should be Grid for {engine_name}"
    );
    assert_eq!(weekdays.children().len(), 7, "Weekdays has 7 items");

    let days_grid = &root.children()[2];
    assert_eq!(
        days_grid.tag(),
        NodeTag::Grid,
        "Days should be Grid for {engine_name}"
    );
    assert_eq!(days_grid.children().len(), 42, "Days grid has 42 cells");
}

/// Checks the calendar's navigation functions: previous month (still rendering its three
/// parts), next month and back to today.
fn assert_calendar_navigates(cal_mod: &mut dyn AnyModulePort) {
    // Test navigation function calls
    assert!(
        cal_mod
            .call_function(&FunctionName::new("prev_month"))
            .is_ok()
    );
    let prev_root = render_on(cal_mod, "DP-1");
    assert_eq!(prev_root.children().len(), 3);

    assert!(
        cal_mod
            .call_function(&FunctionName::new("next_month"))
            .is_ok()
    );
    assert!(
        cal_mod
            .call_function(&FunctionName::new("reset_today"))
            .is_ok()
    );
}

/// A text measurer that gives every character 7px and every line 16px.
struct Glyphs;

impl cranky_canvas::ports::text::TextMeasurer for Glyphs {
    fn measure(
        &mut self,
        text: &str,
        _font: cranky_canvas::ports::text::TextFont<'_>,
    ) -> cranky_primitives::geometry::Size {
        cranky_primitives::geometry::Size::new(
            u32::try_from(text.chars().count())
                .unwrap_or(0)
                .saturating_mul(7),
            16,
        )
    }
}

/// Resolves styles from the shipped base and calendar sheets.
fn calendar_style_resolver() -> cranky_render::styling::adapters::fs_loader::CompositeStyleResolver
{
    use cranky_render::styling::adapters::lightningcss::LightningCssAdapter;
    use cranky_render::styling::domain::StyleSheetName;
    use cranky_render::styling::ports::CssParserPort;

    let parser = LightningCssAdapter::new();
    macro_rules! sheet {
        ($file:literal) => {
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/styles/",
                $file
            ))
        };
    }
    let sheets = [
        ("base", sheet!("base.css")),
        ("calendar", sheet!("calendar.css")),
    ]
    .into_iter()
    .map(|(sheet_name, css)| {
        parser
            .parse_stylesheet(StyleSheetName::new(sheet_name).unwrap(), css)
            .unwrap()
    })
    .collect();
    cranky_render::styling::adapters::fs_loader::CompositeStyleResolver::new(sheets)
}

/// The built-in calendar of `engine_name`, refreshed to 2026-10-15T12:00:00Z, styled by
/// `resolver` and laid out in a 280px-wide host.
fn lay_out_calendar(
    env: &TestHome,
    engine_name: &str,
    resolver: &cranky_render::styling::adapters::fs_loader::CompositeStyleResolver,
) -> cranky_render::layout_engine::domain::RenderNode {
    use cranky_primitives::SizeConstraint;
    use cranky_primitives::geometry::Position;
    use cranky_render::layout_engine::adapters::taffy::TaffyLayoutAdapter;
    use cranky_render::layout_engine::domain::LayoutRoot;
    use cranky_render::layout_engine::ports::LayoutEnginePort;

    let mut cal = init_builtin(env, ("calendar", engine_name), ModuleOptions::default());
    // 2026-10-15T12:00:00Z
    refresh_time(cal.as_mut(), 1_792_065_600);

    let styled = render_on(cal.as_ref(), "DP-1").resolve_styles(&StylePass::new(
        resolver,
        &cranky_primitives::BarVariant::of_bar(BarName::main()),
    ));
    let mut engine = TaffyLayoutAdapter::new();
    engine
        .calculate_layout(
            LayoutRoot::new(
                styled,
                Position::new(0, 0),
                SizeConstraint::new(Some(280), None),
            ),
            &mut Glyphs,
        )
        .unwrap()
}

/// The x of the first seven day cells, one week, of the laid-out calendar `tree`.
fn first_week_columns(
    tree: &cranky_render::layout_engine::domain::RenderNode,
    engine_name: &str,
) -> Vec<i32> {
    use cranky_render::layout_engine::domain::RenderNode;
    let RenderNode::Flex { children, .. } = tree else {
        panic!("{engine_name}: flex root")
    };
    let RenderNode::Grid { children: days, .. } = &children[2] else {
        panic!("{engine_name}: day grid")
    };
    days.iter().take(7).map(|day| day.rect().x()).collect()
}

/// Checks that the columns at `column_positions` spread more than 30px apart at an even
/// step.
fn assert_even_columns(column_positions: &[i32], engine_name: &str) {
    let step = column_positions[1]
        .checked_sub(column_positions[0])
        .unwrap();
    assert!(
        step > 30,
        "{engine_name}: columns should spread, got {column_positions:?}"
    );
    assert!(
        column_positions.windows(2).all(|pair| {
            let gap = pair[1].checked_sub(pair[0]).unwrap();
            gap.checked_sub(step).unwrap().abs() <= 1
        }),
        "{engine_name}: even columns {column_positions:?}"
    );
}

/// Issue #9, end to end on the shipped assets: the calendar laid out at
/// the 280px host its embedder resolved, for both script engines.
#[test]
fn test_calendar_fills_its_host_lua_and_rhai() {
    let resolver = calendar_style_resolver();
    let env = get_test_env();
    let mut laid_out = Vec::new();

    for engine_name in ["lua", "rhai"] {
        let tree = lay_out_calendar(&env, engine_name, &resolver);

        // The root fills the 280px host; the 260px min-height is gone,
        // so the popup follows the content.
        assert_eq!(tree.rect().width(), 280, "{engine_name}: root fills host");
        assert!(
            tree.rect().height() < 260,
            "{engine_name}: no dead space, got {}",
            tree.rect().height()
        );

        // 7 equal columns spanning the padded root (280 - 2*12 - 2*1 border).
        let column_positions = first_week_columns(&tree, engine_name);
        assert_even_columns(&column_positions, engine_name);
        laid_out.push((tree.rect().height(), column_positions));
    }
    assert_eq!(
        laid_out[0], laid_out[1],
        "lua and rhai must lay out identically"
    );
}

/// One calendar scenario: the moment the widget is refreshed to, its `first_day_of_week`, how
/// many months it is navigated (negative goes back), and what the viewed month must render.
struct CalendarCase {
    name: &'static str,
    unix_seconds: i64,
    monday_first: Option<&'static str>,
    months_forward: i32,
    title: &'static str,
    weekdays: [&'static str; 7],
    leading: usize,
    month_days: usize,
    first_week: [&'static str; 7],
    today_cell: Option<usize>,
}

const SUNDAY_FIRST: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];
const MONDAY_FIRST: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];

/// Every scenario, with values worked out independently of both scripts.
const CASES: &[CalendarCase] = &[
    CalendarCase {
        name: "september 2026, sunday first",
        unix_seconds: 1_789_473_600,
        monday_first: None,
        months_forward: 0,
        title: "September 2026",
        weekdays: SUNDAY_FIRST,
        leading: 2,
        month_days: 30,
        first_week: ["30", "31", "1", "2", "3", "4", "5"],
        today_cell: Some(16),
    },
    CalendarCase {
        name: "september 2026, monday first",
        unix_seconds: 1_789_473_600,
        monday_first: Some("monday"),
        months_forward: 0,
        title: "September 2026",
        weekdays: MONDAY_FIRST,
        leading: 1,
        month_days: 30,
        first_week: ["31", "1", "2", "3", "4", "5", "6"],
        today_cell: Some(15),
    },
    CalendarCase {
        name: "february 2028 is a leap month",
        unix_seconds: 1_833_796_800,
        monday_first: None,
        months_forward: 0,
        title: "February 2028",
        weekdays: SUNDAY_FIRST,
        leading: 2,
        month_days: 29,
        first_week: ["30", "31", "1", "2", "3", "4", "5"],
        today_cell: Some(11),
    },
    CalendarCase {
        name: "february 2028, monday first",
        unix_seconds: 1_833_796_800,
        monday_first: Some("Monday"),
        months_forward: 0,
        title: "February 2028",
        weekdays: MONDAY_FIRST,
        leading: 1,
        month_days: 29,
        first_week: ["31", "1", "2", "3", "4", "5", "6"],
        today_cell: Some(10),
    },
    CalendarCase {
        name: "february 2000 is leap: divisible by 400",
        unix_seconds: 950_184_000,
        monday_first: None,
        months_forward: 0,
        title: "February 2000",
        weekdays: SUNDAY_FIRST,
        leading: 2,
        month_days: 29,
        first_week: ["30", "31", "1", "2", "3", "4", "5"],
        today_cell: Some(11),
    },
    CalendarCase {
        name: "february 1900 is not leap: divisible by 100",
        unix_seconds: -2_205_489_600,
        monday_first: None,
        months_forward: 0,
        title: "February 1900",
        weekdays: SUNDAY_FIRST,
        leading: 4,
        month_days: 28,
        first_week: ["28", "29", "30", "31", "1", "2", "3"],
        today_cell: Some(13),
    },
    CalendarCase {
        name: "february 2100 is not leap: divisible by 100",
        unix_seconds: 4_105_944_000,
        monday_first: None,
        months_forward: 0,
        title: "February 2100",
        weekdays: SUNDAY_FIRST,
        leading: 1,
        month_days: 28,
        first_week: ["31", "1", "2", "3", "4", "5", "6"],
        today_cell: Some(10),
    },
    CalendarCase {
        name: "next month wraps december into january",
        unix_seconds: 1_797_336_000,
        monday_first: None,
        months_forward: 1,
        title: "January 2027",
        weekdays: SUNDAY_FIRST,
        leading: 5,
        month_days: 31,
        first_week: ["27", "28", "29", "30", "31", "1", "2"],
        today_cell: None,
    },
    CalendarCase {
        name: "previous month wraps january into december",
        unix_seconds: 1_768_478_400,
        monday_first: None,
        months_forward: -1,
        title: "December 2025",
        weekdays: SUNDAY_FIRST,
        leading: 1,
        month_days: 31,
        first_week: ["30", "1", "2", "3", "4", "5", "6"],
        today_cell: None,
    },
    CalendarCase {
        name: "previous month wrap, monday first, no leading days",
        unix_seconds: 1_768_478_400,
        monday_first: Some("monday"),
        months_forward: -1,
        title: "December 2025",
        weekdays: MONDAY_FIRST,
        leading: 0,
        month_days: 31,
        first_week: ["1", "2", "3", "4", "5", "6", "7"],
        today_cell: None,
    },
];

/// The calendar of `engine_name` refreshed and navigated as `case` says.
fn calendar_for(env: &TestHome, engine_name: &str, case: &CalendarCase) -> VNode {
    let mut options = std::collections::HashMap::new();
    if let Some(week_start) = case.monday_first {
        options.insert(
            "first_day_of_week".to_string(),
            cranky_primitives::DynamicValue::String(week_start.to_string()),
        );
    }
    let mut cal = init_builtin(env, ("calendar", engine_name), ModuleOptions::new(options));
    refresh_time(cal.as_mut(), case.unix_seconds);
    let function = if case.months_forward < 0 {
        "prev_month"
    } else {
        "next_month"
    };
    for _ in 0..case.months_forward.unsigned_abs() {
        call_on(cal.as_mut(), function, Some("DP-1"));
    }
    render_on(cal.as_ref(), "DP-1")
}

/// Calls the calendar function `function` as a click on `monitor` (none for a click that names
/// no monitor).
fn call_on(cal: &mut dyn AnyModulePort, function: &str, monitor: Option<&str>) {
    let monitor = monitor.map(MonitorId::new);
    let args = ScriptArgs::new(ScriptCtx::click(monitor.as_ref()), &[]);
    cal.call_function_with_args(&FunctionName::new(function), &args)
        .unwrap();
}

/// The `(text, is today)` of every cell of the day grid of the calendar `root`.
fn day_cells(root: &VNode) -> Vec<(String, bool)> {
    let grid = root.children()[2].children().iter();
    let mut cells = Vec::new();
    for cell in grid {
        let mut texts = Vec::new();
        super::tests::collect_texts(cell, &mut texts);
        let is_today = cell
            .class_names()
            .is_some_and(|classes| classes.iter().any(|class| class.as_str() == "today"));
        cells.push((texts.concat(), is_today));
    }
    cells
}

/// The texts of the seven weekday labels of the calendar `root`.
fn weekday_labels(root: &VNode) -> Vec<String> {
    let mut texts = Vec::new();
    super::tests::collect_texts(&root.children()[1], &mut texts);
    texts
}

/// The title text of the header of the calendar `root`.
fn title_of(root: &VNode) -> String {
    let mut texts = Vec::new();
    super::tests::collect_texts(&root.children()[0], &mut texts);
    texts.get(1).cloned().unwrap_or_default()
}

/// Checks the rendered calendar `root` against `case`.
fn assert_case(root: &VNode, case: &CalendarCase, engine_name: &str) {
    let label = format!("{engine_name}: {}", case.name);
    assert_eq!(title_of(root), case.title, "{label}: title");
    assert_eq!(weekday_labels(root), case.weekdays, "{label}: weekdays");

    let cells = day_cells(root);
    assert_eq!(cells.len(), 42, "{label}: cells");
    let today: Vec<usize> = cells
        .iter()
        .enumerate()
        .filter_map(|(index, (_, is_today))| is_today.then_some(index))
        .collect();
    assert_eq!(
        today,
        case.today_cell.into_iter().collect::<Vec<_>>(),
        "{label}: today cell"
    );
    let texts: Vec<&str> = cells.iter().map(|(text, _)| text.as_str()).collect();
    assert_eq!(
        texts.get(..7),
        Some(&case.first_week[..]),
        "{label}: first week"
    );
    assert_month_span(&texts, case, &label);
}

/// Checks that the days of `texts` run from `1` after the leading days to the last day of the
/// month, then restart at `1` for the trailing days.
fn assert_month_span(texts: &[&str], case: &CalendarCase, label: &str) {
    let first_day = texts.get(case.leading);
    assert_eq!(
        first_day,
        Some(&"1"),
        "{label}: day 1 follows the leading days"
    );
    let trailing_start = case.leading.saturating_add(case.month_days);
    let last_day = case.month_days.to_string();
    assert_eq!(
        texts.get(trailing_start.saturating_sub(1)),
        Some(&last_day.as_str()),
        "{label}: last day of the month"
    );
    assert_eq!(
        texts.get(trailing_start),
        Some(&"1"),
        "{label}: trailing days start after the month length"
    );
}

/// Dates, week start, leap years and the year wrap, in both script engines.
#[test]
fn test_calendar_renders_expected_months_lua_and_rhai() {
    let env = get_test_env();
    for engine_name in ["lua", "rhai"] {
        for case in CASES {
            assert_case(&calendar_for(&env, engine_name, case), case, engine_name);
        }
    }
}

/// Paging on one monitor leaves the month of another unchanged, and `reset_today` brings back
/// only the monitor it was called for, in both script engines.
#[test]
fn test_calendar_pages_each_monitor_on_its_own_lua_and_rhai() {
    let env = get_test_env();
    for engine_name in ["lua", "rhai"] {
        let mut cal = init_builtin(&env, ("calendar", engine_name), ModuleOptions::default());
        // 2026-09-16T12:00:00Z
        refresh_time(cal.as_mut(), 1_789_473_600);
        let title = |cal: &dyn AnyModulePort, monitor| title_of(&render_on(cal, monitor));

        call_on(cal.as_mut(), "prev_month", Some("DP-1"));
        call_on(cal.as_mut(), "prev_month", Some("DP-1"));
        call_on(cal.as_mut(), "next_month", Some("DP-2"));
        assert_eq!(title(cal.as_ref(), "DP-1"), "July 2026", "{engine_name}");
        assert_eq!(title(cal.as_ref(), "DP-2"), "October 2026", "{engine_name}");
        assert_eq!(
            title(cal.as_ref(), "HDMI-1"),
            "September 2026",
            "{engine_name}"
        );

        call_on(cal.as_mut(), "reset_today", Some("DP-1"));
        assert_eq!(
            title(cal.as_ref(), "DP-1"),
            "September 2026",
            "{engine_name}"
        );
        assert_eq!(title(cal.as_ref(), "DP-2"), "October 2026", "{engine_name}");
    }
}

/// A click that names no monitor pages nothing, and a monitor that never paged follows the
/// time signal.
#[test]
fn test_calendar_ignores_a_click_without_a_monitor_lua_and_rhai() {
    let env = get_test_env();
    for engine_name in ["lua", "rhai"] {
        let mut cal = init_builtin(&env, ("calendar", engine_name), ModuleOptions::default());
        refresh_time(cal.as_mut(), 1_789_473_600);
        call_on(cal.as_mut(), "next_month", None);
        call_on(cal.as_mut(), "reset_today", None);
        assert_eq!(
            title_of(&render_on(cal.as_ref(), "DP-1")),
            "September 2026",
            "{engine_name}"
        );
        // 2026-10-16T12:00:00Z: a monitor that never paged moves on with the time.
        refresh_time(cal.as_mut(), 1_792_152_000);
        assert_eq!(
            title_of(&render_on(cal.as_ref(), "DP-1")),
            "October 2026",
            "{engine_name}"
        );
    }
}

/// Before the first time signal the calendar shows the system's current month and highlights
/// today, whatever the date.
#[test]
fn test_calendar_shows_today_before_the_first_time_signal_lua_and_rhai() {
    let env = get_test_env();
    for engine_name in ["lua", "rhai"] {
        let mut cal = init_builtin(&env, ("calendar", engine_name), ModuleOptions::default());
        let now = cranky_time::Clock::new().now();
        let root = render_on(cal.as_ref(), "DP-1");
        assert_eq!(title_of(&root), now.format("%B %Y"), "{engine_name}");
        let today: Vec<String> = day_cells(&root)
            .into_iter()
            .filter_map(|(text, is_today)| is_today.then_some(text))
            .collect();
        assert_eq!(today, [now.format("%-d")], "{engine_name}");

        call_on(cal.as_mut(), "next_month", Some("DP-1"));
        assert_ne!(title_of(&render_on(cal.as_ref(), "DP-1")), title_of(&root));
    }
}

/// The position of the highlighted day among `cells`.
fn highlighted(cells: &[(String, bool)]) -> usize {
    cells
        .iter()
        .position(|(_, is_today)| *is_today)
        .expect("a highlighted day")
}

/// The cells follow the day: the highlight moves to the next day, in both script engines.
#[test]
fn test_calendar_cells_follow_the_day_lua_and_rhai() {
    let env = get_test_env();
    for engine_name in ["lua", "rhai"] {
        let mut cal = init_builtin(&env, ("calendar", engine_name), ModuleOptions::default());
        // 2026-09-16T12:00:00Z
        refresh_time(cal.as_mut(), 1_789_473_600);
        let first = day_cells(&render_on(cal.as_ref(), "DP-1"));
        assert_eq!(
            day_cells(&render_on(cal.as_ref(), "DP-1")),
            first,
            "{engine_name}: a repeated render"
        );
        refresh_time(cal.as_mut(), 1_789_473_600 + 86_400);
        let next_day = day_cells(&render_on(cal.as_ref(), "DP-1"));
        assert_eq!(
            highlighted(&next_day),
            highlighted(&first) + 1,
            "{engine_name}"
        );
    }
}

/// The cells follow the paged month and come back with `reset_today`, in both script engines.
#[test]
fn test_calendar_cells_follow_the_paged_month_lua_and_rhai() {
    let env = get_test_env();
    for engine_name in ["lua", "rhai"] {
        let mut cal = init_builtin(&env, ("calendar", engine_name), ModuleOptions::default());
        refresh_time(cal.as_mut(), 1_789_473_600);
        let september = day_cells(&render_on(cal.as_ref(), "DP-1"));
        call_on(cal.as_mut(), "next_month", Some("DP-1"));
        let october = day_cells(&render_on(cal.as_ref(), "DP-1"));
        assert!(
            october.iter().all(|(_, is_today)| !is_today),
            "{engine_name}"
        );
        assert_ne!(october, september, "{engine_name}");
        call_on(cal.as_mut(), "reset_today", Some("DP-1"));
        assert_eq!(
            day_cells(&render_on(cal.as_ref(), "DP-1")),
            september,
            "{engine_name}"
        );
    }
}

/// Each monitor keeps its own cells: paging one never changes what another renders, and a
/// render that names no monitor is rebuilt fresh, in both script engines.
#[test]
fn test_calendar_cells_are_kept_per_monitor_lua_and_rhai() {
    let env = get_test_env();
    for engine_name in ["lua", "rhai"] {
        let mut cal = init_builtin(&env, ("calendar", engine_name), ModuleOptions::default());
        refresh_time(cal.as_mut(), 1_789_473_600);
        let september = day_cells(&render_on(cal.as_ref(), "DP-1"));
        call_on(cal.as_mut(), "next_month", Some("DP-2"));
        let october = day_cells(&render_on(cal.as_ref(), "DP-2"));
        assert_ne!(october, september, "{engine_name}");
        assert_eq!(
            day_cells(&render_on(cal.as_ref(), "DP-1")),
            september,
            "{engine_name}"
        );
        assert_eq!(
            day_cells(&render_on(cal.as_ref(), "DP-2")),
            october,
            "{engine_name}"
        );
    }
}

/// The weekday header follows `first_day_of_week` once initialised, in both script engines.
#[test]
fn test_calendar_weekdays_follow_the_week_start_lua_and_rhai() {
    let env = get_test_env();
    for (engine_name, option, first_label) in [
        ("lua", "monday", "Mo"),
        ("rhai", "monday", "Mo"),
        ("lua", "sunday", "Su"),
        ("rhai", "sunday", "Su"),
    ] {
        let options = std::collections::HashMap::from([(
            "first_day_of_week".to_string(),
            cranky_primitives::DynamicValue::String(option.to_string()),
        )]);
        let cal = init_builtin(&env, ("calendar", engine_name), ModuleOptions::new(options));
        let labels = weekday_labels(&render_on(cal.as_ref(), "DP-1"));
        assert_eq!(
            labels.first().map(String::as_str),
            Some(first_label),
            "{engine_name}"
        );
        assert_eq!(labels, weekday_labels(&render_on(cal.as_ref(), "DP-1")));
    }
}
