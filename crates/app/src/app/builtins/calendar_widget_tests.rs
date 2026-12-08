//! Tests of the built-in calendar widget, each one run against both the Lua and the Rhai script
//! so the two stay mirrored.

use super::tests::{get_test_env, init_builtin, refresh_time, render_on};
use super::*;
use cranky_primitives::{BarName, FunctionName, ModuleOptions};
use cranky_render::vdom::domain::styling_bridge::StylePass;
use cranky_render::vdom::domain::{NodeTag, VNode};
use cranky_test_utils::TestHome;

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

    let styled =
        render_on(cal.as_ref(), "DP-1").resolve_styles(&StylePass::new(resolver, &BarName::main()));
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
