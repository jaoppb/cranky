//! Tests of the built-in calendar module, each one run against both the Lua and the Rhai script
//! so the two stay mirrored.

use super::tests::{get_test_env, init_builtin, refresh_time, render_on};
use super::*;
use cranky_events::core::PointerButton;
use cranky_module_runtime::ports::{ScriptArgs, ScriptCtx};
use cranky_primitives::{BarName, DynamicValue, FunctionName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::styling_bridge::StylePass;
use cranky_render::vdom::domain::{NodeTag, UiAction, VNode};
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

/// Whether `css` has a rule whose selector list names `selector` as a class, bare, last of a
/// compound (`.day.today`) or with a pseudo-class.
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
            candidate
                .split_once(':')
                .map_or(candidate, |(bare, _)| bare)
                .ends_with(selector)
        })
}

macro_rules! sheet {
    ($file:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/styles/",
            $file
        ))
    };
}

/// The built-in sheets that draw the calendar, by name.
const SHEETS: [(&str, &str); 4] = [
    ("base", sheet!("base.css")),
    ("card", sheet!("card.css")),
    ("parts", sheet!("parts.css")),
    ("calendar", sheet!("calendar.css")),
];

/// The classes of the calendar of `engine_name` on 2026-09-01.
fn emitted_classes(env: &TestHome, engine_name: &str) -> std::collections::BTreeSet<String> {
    let mut module = init_builtin(env, ("calendar", engine_name), ModuleOptions::default());
    refresh_time(module.as_mut(), 1_788_264_000);
    let mut classes = std::collections::BTreeSet::new();
    collect_classes(&render_on(module.as_ref(), "DP-1"), &mut classes);
    classes
}

/// Every class the calendar emits is targeted by one of its sheets, so no class name is a hook
/// that does not exist.
#[test]
fn test_every_class_the_calendar_emits_is_targeted_by_a_built_in_sheet() {
    let env = get_test_env();
    for engine_name in ["lua", "rhai"] {
        let classes = emitted_classes(&env, engine_name);
        assert!(classes.contains("nav"), "{engine_name}: {classes:?}");
        assert!(!classes.contains("btn"), "{engine_name}: {classes:?}");
        for class in &classes {
            let selector = format!(".{class}");
            assert!(
                SHEETS.iter().any(|(_, css)| has_rule(css, &selector)),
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
        2,
        "Root should have 2 children (band, body) for {engine_name}"
    );

    let header = &root.children()[0];
    assert_eq!(
        header.children().len(),
        2,
        "Header has the title and the chips"
    );
    assert_eq!(chips_of(root).len(), 2, "prev and next");

    assert_calendar_grids(root, engine_name);
}

/// The chips at the right of the heading band of the calendar `root`.
fn chips_of(root: &VNode) -> &[VNode] {
    root.children()[0].children()[1].children()
}

/// The weekday header grid of the calendar `root`.
fn weekdays_of(root: &VNode) -> &VNode {
    &root.children()[1].children()[0]
}

/// The day grid of the calendar `root`.
fn days_of(root: &VNode) -> &VNode {
    &root.children()[1].children()[1]
}

/// Checks the weekday and day grids of the calendar `root` rendered with `engine_name`.
fn assert_calendar_grids(root: &VNode, engine_name: &str) {
    let weekdays = weekdays_of(root);
    assert_eq!(
        weekdays.tag(),
        NodeTag::Grid,
        "Weekdays should be Grid for {engine_name}"
    );
    assert_eq!(weekdays.children().len(), 7, "Weekdays has 7 items");

    let days_grid = days_of(root);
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
    assert_eq!(prev_root.children().len(), 2);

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

/// Resolves styles from the sheets that draw the calendar.
fn calendar_style_resolver() -> cranky_render::styling::adapters::fs_loader::CompositeStyleResolver
{
    use cranky_render::styling::adapters::lightningcss::LightningCssAdapter;
    use cranky_render::styling::domain::StyleSheetName;
    use cranky_render::styling::ports::CssParserPort;

    let parser = LightningCssAdapter::new();
    let sheets = SHEETS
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
    lay_out_with(
        env,
        (engine_name, ModuleOptions::default()),
        (resolver, 280),
    )
}

/// `lay_out_calendar` with the module's `options` and a `width`px-wide host.
fn lay_out_with(
    env: &TestHome,
    (engine_name, options): (&str, ModuleOptions),
    (resolver, width): (
        &cranky_render::styling::adapters::fs_loader::CompositeStyleResolver,
        u32,
    ),
) -> cranky_render::layout_engine::domain::RenderNode {
    use cranky_primitives::SizeConstraint;
    use cranky_primitives::geometry::Position;
    use cranky_render::layout_engine::adapters::taffy::TaffyLayoutAdapter;
    use cranky_render::layout_engine::domain::LayoutRoot;
    use cranky_render::layout_engine::ports::LayoutEnginePort;

    let mut cal = init_builtin(env, ("calendar", engine_name), options);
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
                SizeConstraint::new(Some(width), None),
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
    let RenderNode::Flex { children: body, .. } = &children[1] else {
        panic!("{engine_name}: body")
    };
    let RenderNode::Grid { children: days, .. } = &body[1] else {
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

        // 7 equal columns spanning the body inside its padding.
        let column_positions = first_week_columns(&tree, engine_name);
        assert_even_columns(&column_positions, engine_name);
        laid_out.push((tree.rect().height(), column_positions));
    }
    assert_eq!(
        laid_out[0], laid_out[1],
        "lua and rhai must lay out identically"
    );
}

/// One calendar scenario: the moment the module is refreshed to, its `first_day_of_week`, how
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

const SUNDAY_FIRST: [&str; 7] = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"];
const MONDAY_FIRST: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];

/// Every scenario, with values worked out independently of both scripts.
const CASES: &[CalendarCase] = &[
    CalendarCase {
        name: "september 2026, sunday first",
        unix_seconds: 1_789_473_600,
        monday_first: None,
        months_forward: 0,
        title: "SEPTEMBER 2026",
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
        title: "SEPTEMBER 2026",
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
        title: "FEBRUARY 2028",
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
        title: "FEBRUARY 2028",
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
        title: "FEBRUARY 2000",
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
        title: "FEBRUARY 1900",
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
        title: "FEBRUARY 2100",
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
        title: "JANUARY 2027",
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
        title: "DECEMBER 2025",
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
        title: "DECEMBER 2025",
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
            DynamicValue::String(week_start.to_string()),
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
    let grid = days_of(root).children().iter();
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
    super::tests::collect_texts(weekdays_of(root), &mut texts);
    texts
}

/// The title text of the header of the calendar `root`.
fn title_of(root: &VNode) -> String {
    let mut texts = Vec::new();
    super::tests::collect_texts(&root.children()[0], &mut texts);
    texts.first().cloned().unwrap_or_default()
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
        assert_eq!(title(cal.as_ref(), "DP-1"), "JULY 2026", "{engine_name}");
        assert_eq!(title(cal.as_ref(), "DP-2"), "OCTOBER 2026", "{engine_name}");
        assert_eq!(
            title(cal.as_ref(), "HDMI-1"),
            "SEPTEMBER 2026",
            "{engine_name}"
        );

        call_on(cal.as_mut(), "reset_today", Some("DP-1"));
        assert_eq!(
            title(cal.as_ref(), "DP-1"),
            "SEPTEMBER 2026",
            "{engine_name}"
        );
        assert_eq!(title(cal.as_ref(), "DP-2"), "OCTOBER 2026", "{engine_name}");
    }
}

/// Paging goes across the ends of a year, in both script engines.
#[test]
fn test_calendar_pages_across_the_years_lua_and_rhai() {
    let env = get_test_env();
    for engine_name in ["lua", "rhai"] {
        let mut cal = init_builtin(&env, ("calendar", engine_name), ModuleOptions::default());
        // 2027-01-02T12:00:00Z
        refresh_time(cal.as_mut(), 1_798_891_200);
        call_on(cal.as_mut(), "prev_month", Some("DP-1"));
        let before = title_of(&render_on(cal.as_ref(), "DP-1"));
        assert_eq!(before, "DECEMBER 2026", "{engine_name}");
        call_on(cal.as_mut(), "next_month", Some("DP-1"));
        let back = title_of(&render_on(cal.as_ref(), "DP-1"));
        assert_eq!(back, "JANUARY 2027", "{engine_name}");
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
            "SEPTEMBER 2026",
            "{engine_name}"
        );
        // 2026-10-16T12:00:00Z: a monitor that never paged moves on with the time.
        refresh_time(cal.as_mut(), 1_792_152_000);
        assert_eq!(
            title_of(&render_on(cal.as_ref(), "DP-1")),
            "OCTOBER 2026",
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
        assert_eq!(
            title_of(&root),
            now.format("%B %Y").to_uppercase(),
            "{engine_name}"
        );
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
        ("lua", "monday", "MO"),
        ("rhai", "monday", "MO"),
        ("lua", "sunday", "SU"),
        ("rhai", "sunday", "SU"),
    ] {
        let options = std::collections::HashMap::from([(
            "first_day_of_week".to_string(),
            DynamicValue::String(option.to_string()),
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

const ENGINES: [&str; 2] = ["lua", "rhai"];

fn calendar_options(entries: &[(&str, DynamicValue)]) -> ModuleOptions {
    ModuleOptions::new(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), value.clone()))
            .collect(),
    )
}

fn text_value(value: &str) -> DynamicValue {
    DynamicValue::String(value.to_string())
}

fn full_with_weeks() -> ModuleOptions {
    calendar_options(&[
        ("size", text_value("full")),
        ("week_numbers", DynamicValue::Bool(true)),
    ])
}

fn texts_of(node: &VNode) -> Vec<String> {
    let mut texts = Vec::new();
    super::tests::collect_texts(node, &mut texts);
    texts
}

fn classes_of(node: &VNode) -> Vec<String> {
    node.class_names()
        .into_iter()
        .flatten()
        .map(|class| class.as_str().to_string())
        .collect()
}

/// The six week numbers of the day grid of `root`, checking that each leads a row of eight.
fn week_column(root: &VNode) -> Vec<String> {
    let cells = days_of(root).children();
    assert_eq!(cells.len(), 48);
    cells
        .iter()
        .step_by(8)
        .inspect(|cell| assert_eq!(classes_of(cell), ["week"]))
        .flat_map(texts_of)
        .collect()
}

/// A month, how it is reached, and the ISO week of each of its six rows.
struct WeekCase {
    unix_seconds: i64,
    first_day: &'static str,
    months_forward: u32,
    weeks: [&'static str; 6],
}

/// Worked out independently of both scripts.
const WEEK_CASES: &[WeekCase] = &[
    // December 2026: 2026-12-28 starts week 53.
    WeekCase {
        unix_seconds: 1_797_336_000,
        first_day: "monday",
        months_forward: 0,
        weeks: ["49", "50", "51", "52", "53", "1"],
    },
    WeekCase {
        unix_seconds: 1_797_336_000,
        first_day: "sunday",
        months_forward: 0,
        weeks: ["49", "50", "51", "52", "53", "1"],
    },
    // January 2027: 2027-01-04 is week 1.
    WeekCase {
        unix_seconds: 1_797_336_000,
        first_day: "monday",
        months_forward: 1,
        weeks: ["53", "1", "2", "3", "4", "5"],
    },
    // December 2024: 2024-12-30 is week 1.
    WeekCase {
        unix_seconds: 1_734_264_000,
        first_day: "monday",
        months_forward: 0,
        weeks: ["48", "49", "50", "51", "52", "1"],
    },
    WeekCase {
        unix_seconds: 1_734_264_000,
        first_day: "sunday",
        months_forward: 0,
        weeks: ["49", "50", "51", "52", "1", "2"],
    },
    // January 2021: its first row belongs to the leap year 2020, which has 53 weeks.
    WeekCase {
        unix_seconds: 1_610_712_000,
        first_day: "monday",
        months_forward: 0,
        weeks: ["53", "1", "2", "3", "4", "5"],
    },
];

fn assert_weeks(env: &TestHome, engine: &str, case: &WeekCase) {
    let options = calendar_options(&[
        ("week_numbers", DynamicValue::Bool(true)),
        ("first_day_of_week", text_value(case.first_day)),
    ]);
    let mut cal = init_builtin(env, ("calendar", engine), options);
    refresh_time(cal.as_mut(), case.unix_seconds);
    for _ in 0..case.months_forward {
        call_on(cal.as_mut(), "next_month", Some("DP-1"));
    }
    let root = render_on(cal.as_ref(), "DP-1");
    let label = format!("{engine} {} {}", case.unix_seconds, case.first_day);
    assert_eq!(week_column(&root), case.weeks, "{label}");
    let header = weekdays_of(&root).children();
    assert_eq!(header.len(), 8, "{label}");
    assert_eq!(texts_of(&header[0]), [""], "{label}: blank week header");
}

#[test]
fn test_calendar_numbers_each_row_with_the_iso_week_of_its_thursday_lua_and_rhai() {
    let env = get_test_env();
    for engine in ENGINES {
        for case in WEEK_CASES {
            assert_weeks(&env, engine, case);
        }
    }
}

/// The script function the left click of `node` calls.
fn left_click_of(node: &VNode) -> String {
    match node
        .on_click()
        .and_then(|clicks| clicks.get(PointerButton::Left))
    {
        Some(UiAction::ScriptCall(call)) => call.function().as_str().to_string(),
        other => panic!("a script call, got {other:?}"),
    }
}

#[test]
fn test_calendar_full_adds_the_class_and_a_today_button_that_resets_lua_and_rhai() {
    let env = get_test_env();
    for engine in ENGINES {
        let options = calendar_options(&[("size", text_value("Full"))]);
        let mut cal = init_builtin(&env, ("calendar", engine), options);
        refresh_time(cal.as_mut(), 1_789_473_600);
        call_on(cal.as_mut(), "next_month", Some("DP-1"));
        let root = render_on(cal.as_ref(), "DP-1");
        assert_eq!(
            classes_of(&root),
            ["root", "full", "card", "banded"],
            "{engine}"
        );
        let chips = chips_of(&root);
        assert_eq!(chips.len(), 3, "{engine}");
        assert_eq!(texts_of(&chips[1]), ["today"], "{engine}");
        let function = left_click_of(&chips[1]);
        let title = &root.children()[0].children()[0];
        assert_eq!(left_click_of(title), function, "{engine}: title");
        call_on(cal.as_mut(), &function, Some("DP-1"));
        let back = render_on(cal.as_ref(), "DP-1");
        assert_eq!(title_of(&back), "SEPTEMBER 2026", "{engine}");
    }
}

/// Explicit defaults render what no options do: no new class, button or column.
#[test]
fn test_calendar_default_options_add_nothing_to_the_tree_lua_and_rhai() {
    let env = get_test_env();
    let explicit = [
        ("size", text_value("compact")),
        ("week_numbers", DynamicValue::Bool(false)),
    ];
    for engine in ENGINES {
        for options in [ModuleOptions::default(), calendar_options(&explicit)] {
            let cal = init_builtin(&env, ("calendar", engine), options);
            let root = render_on(cal.as_ref(), "DP-1");
            assert_eq!(classes_of(&root), ["root", "card", "banded"], "{engine}");
            assert_eq!(chips_of(&root).len(), 2, "{engine}");
            assert_eq!(classes_of(days_of(&root)), ["grid"], "{engine}");
            assert_eq!(days_of(&root).children().len(), 42, "{engine}");
        }
    }
}

/// Checks that `value` for the option `name` warns once and renders the default tree.
fn assert_rejected(env: &TestHome, engine: &str, (name, value): (&str, &DynamicValue)) {
    let mut module = None;
    let logs = cranky_test_utils::capture_logs(|| {
        let options = calendar_options(&[(name, value.clone())]);
        module = Some(init_builtin(env, ("calendar", engine), options));
    });
    let label = format!("{engine} {name} {value:?}: {logs}");
    assert_eq!(
        logs.matches(&format!("option {name}")).count(),
        1,
        "{label}"
    );
    let root = render_on(module.unwrap().as_ref(), "DP-1");
    assert_eq!(classes_of(&root), ["root", "card", "banded"], "{label}");
    assert_eq!(weekday_labels(&root), SUNDAY_FIRST, "{label}");
}

#[test]
fn test_calendar_bad_option_keeps_the_default_and_warns_once_lua_and_rhai() {
    let env = get_test_env();
    let rejected = [
        ("size", text_value("huge")),
        ("size", DynamicValue::Number(2.0)),
        ("week_numbers", text_value("true")),
        ("week_numbers", DynamicValue::Number(1.0)),
        ("first_day_of_week", text_value("mondey")),
        ("first_day_of_week", DynamicValue::Bool(true)),
    ];
    for engine in ENGINES {
        for (name, value) in &rejected {
            assert_rejected(&env, engine, (name, value));
        }
    }
}

/// The `(x, width)` of the first row of the day grid, and the height of a day cell.
fn first_row(tree: &cranky_render::layout_engine::domain::RenderNode) -> (Vec<(i32, u32)>, u32) {
    use cranky_render::layout_engine::domain::RenderNode;
    let RenderNode::Flex { children, .. } = tree else {
        panic!("flex root")
    };
    let RenderNode::Flex { children: body, .. } = &children[1] else {
        panic!("body")
    };
    let RenderNode::Grid { children: days, .. } = &body[1] else {
        panic!("day grid")
    };
    let row = days
        .iter()
        .take(8)
        .map(|cell| (cell.rect().x(), cell.rect().width()))
        .collect();
    (row, days[1].rect().height())
}

/// The shipped sheet lays a full calendar with week numbers across the panel: a narrow week
/// column and seven equal day columns up to the right edge, with cells as tall as compact ones.
#[test]
fn test_calendar_full_with_week_numbers_fills_its_host_lua_and_rhai() {
    let resolver = calendar_style_resolver();
    let env = get_test_env();
    for engine in ENGINES {
        let tree = lay_out_with(&env, (engine, full_with_weeks()), (&resolver, 336));
        assert_eq!(tree.rect().width(), 336, "{engine}");
        let (row, full_height) = first_row(&tree);
        assert_eq!(row[0].1, 28, "{engine}: week column {row:?}");
        let days: Vec<i32> = row.iter().skip(1).map(|(x, _)| *x).collect();
        assert_even_columns(&days, engine);
        let right = row[7].0 + i32::try_from(row[7].1).unwrap();
        // 336 less the body's 8px padding.
        assert_eq!(right, 328, "{engine}: {row:?}");
        let compact_options = calendar_options(&[("week_numbers", DynamicValue::Bool(true))]);
        let compact = lay_out_with(&env, (engine, compact_options), (&resolver, 336));
        let (compact_row, compact_height) = first_row(&compact);
        assert_eq!(compact_row[0].1, 26, "{engine}: {compact_row:?}");
        assert_eq!((full_height, compact_height), (24, 24), "{engine}");
    }
}
