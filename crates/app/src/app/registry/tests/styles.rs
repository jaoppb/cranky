//! The style resolver a module's actor gets: `base` first, in the base layer, then the
//! module's own sheets in order, skipping any sheet that cannot be read or parsed.
use super::super::ModuleRegistry;
use cranky_module_runtime::ports::LibraryRecord;
use cranky_primitives::color::{Color, DrawingColor};
use cranky_render::styling::domain::{
    ElementIdentity, ElementQuery, InheritedStyle, StyleSheetName,
};
use cranky_render::styling::ports::StyleResolverPort;

const BASE_RED: &str = "probe { background-color: #ff0000; }";
const PROBE_BLUE: &str = "probe { background-color: #0000ff; }";
/// A sheet lightningcss rejects: an `@import` after a rule.
const UNPARSEABLE: &str = "probe { color: red; } @import 'late.css';";

const RED: Color = Color::rgb(255, 0, 0);
const BLUE: Color = Color::rgb(0, 0, 255);

/// A registry over `home` whose user styles directory holds `sheets` as `(name, css)`.
fn registry_with_user_styles(
    home: &cranky_test_utils::TestHome,
    sheets: &[(&str, &str)],
) -> ModuleRegistry {
    let dir = home.config_dir().as_path().join("styles");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, css) in sheets {
        std::fs::write(dir.join(format!("{name}.css")), css).unwrap();
    }
    ModuleRegistry::new(home.env())
}

/// The solid background the resolver for `styles` gives a bare `probe` element, if any.
fn probe_background(registry: &ModuleRegistry, styles: &[&str]) -> Option<Color> {
    let names: Vec<StyleSheetName> = styles
        .iter()
        .map(|name| StyleSheetName::new(*name).unwrap())
        .collect();
    let resolver = registry.create_style_resolver_for_module(&names, LibraryRecord::default());
    background_of(resolver.as_ref())
}

/// The solid background `resolver` gives a bare `probe` element, if any.
fn background_of(resolver: &dyn StyleResolverPort) -> Option<Color> {
    let query = ElementQuery::new(ElementIdentity::new("probe", None, &[]), &[], None);
    match resolver
        .resolve_style(&query, &InheritedStyle::default())
        .0
        .background()
    {
        Some(DrawingColor::Solid(color)) => Some(*color),
        _ => None,
    }
}

#[test]
fn the_base_sheet_applies_to_a_module_with_no_sheet_of_its_own() {
    let home = cranky_test_utils::TestHome::new("registry-styles");
    let registry = registry_with_user_styles(&home, &[("base", BASE_RED)]);
    assert_eq!(probe_background(&registry, &[]), Some(RED));
}

#[test]
fn a_module_sheet_overrides_the_base_sheet() {
    let home = cranky_test_utils::TestHome::new("registry-styles");
    let registry = registry_with_user_styles(&home, &[("base", BASE_RED), ("probe", PROBE_BLUE)]);
    assert_eq!(probe_background(&registry, &["probe"]), Some(BLUE));
}

/// Of two sheets a module declares, the later one wins for a property both set, which is what
/// lets a module's own sheet change the shared `card` one.
#[test]
fn a_later_module_sheet_overrides_an_earlier_one() {
    let home = cranky_test_utils::TestHome::new("registry-styles");
    let sheets = [("first", BASE_RED), ("second", PROBE_BLUE)];
    let registry = registry_with_user_styles(&home, &sheets);
    assert_eq!(
        probe_background(&registry, &["first", "second"]),
        Some(BLUE)
    );
    assert_eq!(probe_background(&registry, &["second", "first"]), Some(RED));
}

/// Listed after the module's sheet, `base` still yields to it: `base` stays in the base
/// layer, whatever its place in the list.
#[test]
fn base_listed_after_a_module_sheet_still_yields_to_it() {
    let home = cranky_test_utils::TestHome::new("registry-styles");
    let registry = registry_with_user_styles(&home, &[("base", BASE_RED), ("probe", PROBE_BLUE)]);
    assert_eq!(probe_background(&registry, &["probe", "base"]), Some(BLUE));
}

#[test]
fn a_missing_or_unparseable_module_sheet_is_skipped_and_the_next_one_still_loads() {
    let home = cranky_test_utils::TestHome::new("registry-styles");
    let sheets = [("broken", UNPARSEABLE), ("probe", PROBE_BLUE)];
    let registry = registry_with_user_styles(&home, &sheets);
    let styles = ["no-such-sheet", "broken", "probe"];
    assert_eq!(probe_background(&registry, &styles), Some(BLUE));
}

#[test]
fn an_unparseable_base_sheet_is_skipped_and_the_module_sheets_still_load() {
    let home = cranky_test_utils::TestHome::new("registry-styles");
    let registry =
        registry_with_user_styles(&home, &[("base", UNPARSEABLE), ("probe", PROBE_BLUE)]);
    assert_eq!(probe_background(&registry, &[]), None);
    assert_eq!(probe_background(&registry, &["probe"]), Some(BLUE));
}

/// A library loaded after the module started restyles the resolver the module already has, its
/// sheet coming before the module's own.
#[test]
fn a_sheet_a_library_declares_later_joins_the_resolver_before_the_module_sheets() {
    let home = cranky_test_utils::TestHome::new("registry-styles");
    let sheets = [("brought", BASE_RED), ("probe", PROBE_BLUE)];
    let registry = registry_with_user_styles(&home, &sheets);
    let record = LibraryRecord::default();
    let own = [StyleSheetName::new("unrelated").unwrap()];
    let bare = registry.create_style_resolver_for_module(&own, record.clone());
    let probe = [StyleSheetName::new("probe").unwrap()];
    let styled = registry.create_style_resolver_for_module(&probe, record.clone());
    assert_eq!(background_of(bare.as_ref()), None);

    record.declare("words", &[StyleSheetName::new("brought").unwrap()]);

    assert_eq!(background_of(bare.as_ref()), Some(RED));
    assert_eq!(background_of(styled.as_ref()), Some(BLUE));
}
