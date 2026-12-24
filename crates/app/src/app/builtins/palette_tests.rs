//! The built-in palette is declared once, in `base.css`, and every other built-in sheet reaches it
//! through `var()`.

use cranky_render::styling::adapters::fs_loader::CompositeStyleResolver;
use cranky_render::styling::adapters::lightningcss::LightningCssAdapter;
use cranky_render::styling::domain::{
    ClassName, ComputedStyle, ElementIdentity, ElementQuery, InheritedStyle, PseudoClass,
    StyleSheetName,
};
use cranky_render::styling::ports::{CssParserPort, StyleResolverPort};

macro_rules! sheet {
    ($file:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/styles/",
            $file
        ))
    };
}

const BASE: &str = sheet!("base.css");

const MODULE_SHEETS: [(&str, &str); 18] = [
    ("bar", sheet!("bar.css")),
    ("battery", sheet!("battery.css")),
    ("brightness", sheet!("brightness.css")),
    ("calendar", sheet!("calendar.css")),
    ("card", sheet!("card.css")),
    ("clock", sheet!("clock.css")),
    ("drawer_toggle", sheet!("drawer_toggle.css")),
    ("metrics", sheet!("metrics.css")),
    ("metrics_card", sheet!("metrics_card.css")),
    ("metrics_popup", sheet!("metrics_popup.css")),
    ("mpris", sheet!("mpris.css")),
    ("mpris_card", sheet!("mpris_card.css")),
    ("mpris_popup", sheet!("mpris_popup.css")),
    ("quick_actions", sheet!("quick_actions.css")),
    ("slider", sheet!("slider.css")),
    ("systray", sheet!("systray.css")),
    ("volume", sheet!("volume.css")),
    ("workspace", sheet!("workspace.css")),
];

fn resolver(sheets: &[(&str, &str)]) -> CompositeStyleResolver {
    let parser = LightningCssAdapter::new();
    CompositeStyleResolver::new(
        sheets
            .iter()
            .map(|(name, css)| {
                parser
                    .parse_stylesheet(StyleSheetName::new(*name).unwrap(), css)
                    .unwrap()
            })
            .collect(),
    )
}

/// The style of a `flex` carrying `class` (or none), with `pseudo` active.
fn style_of(
    resolver: &CompositeStyleResolver,
    class: &str,
    pseudo: &[PseudoClass],
) -> ComputedStyle {
    let classes = [ClassName::new(class).unwrap()];
    let query = ElementQuery::new(ElementIdentity::new("flex", None, &classes), pseudo, None);
    resolver.resolve_style(&query, &InheritedStyle::default()).0
}

/// Every colour is a literal exactly once, in the palette block of `base.css`: no other built-in
/// sheet repeats one.
#[test]
fn test_no_module_sheet_holds_a_literal_colour() {
    for (name, css) in MODULE_SHEETS {
        let literal = css
            .split('#')
            .skip(1)
            .map(|rest| rest.chars().take_while(char::is_ascii_hexdigit).count())
            .find(|digits| matches!(digits, 3 | 4 | 6 | 8));
        assert_eq!(literal, None, "{name}.css holds a literal colour");
    }
}

/// Every `var(--name)` a module sheet uses is declared in `base.css` or in the sheet itself.
#[test]
fn test_every_variable_a_module_sheet_uses_is_declared() {
    for (name, css) in MODULE_SHEETS {
        for reference in css.split("var(--").skip(1) {
            let variable: String = reference
                .chars()
                .take_while(|char| char.is_ascii_alphanumeric() || *char == '-')
                .collect();
            let declaration = format!("--{variable}:");
            assert!(
                BASE.contains(&declaration) || css.contains(&declaration),
                "{name}.css uses --{variable}, which neither it nor base.css declares"
            );
        }
    }
}

/// A module sheet's `var()` resolves from the palette of `base.css`, which is a different sheet:
/// the palette reaches the modules.
#[test]
fn test_a_module_sheet_resolves_its_colours_from_the_base_palette() {
    let themed = resolver(&[("base", BASE), ("calendar", sheet!("calendar.css"))]);
    let literal = resolver(&[(
        "calendar",
        ".root { background-color: #1a1b26; } .today { background-color: #7aa2f7; }",
    )]);
    for class in ["root", "today"] {
        let resolved = style_of(&themed, class, &[]).background().cloned();
        assert!(resolved.is_some(), ".{class} lost its background");
        assert_eq!(
            resolved,
            style_of(&literal, class, &[]).background().cloned()
        );
    }
}

/// Without the palette the variables resolve to nothing, so the test above is not vacuous.
#[test]
fn test_without_base_the_variables_resolve_to_nothing() {
    let bare = resolver(&[("calendar", sheet!("calendar.css"))]);
    assert_eq!(style_of(&bare, "root", &[]).background(), None);
}

/// The bar root's focus ring is the palette's gradient, from `--accent` to `--accent-alt`.
#[test]
fn test_the_bar_focus_ring_resolves_to_the_palette_gradient() {
    let themed = resolver(&[("base", BASE), ("bar", sheet!("bar.css"))]);
    let plain = format!("{:?}", style_of(&themed, "root", &[]));
    let focused = format!("{:?}", style_of(&themed, "root", &[PseudoClass::Focused]));
    let ring = "Gradient([Color { red: 122, green: 162, blue: 247, alpha: 255 }, \
                Color { red: 187, green: 154, blue: 247, alpha: 255 }], 45.0)";
    assert!(!plain.contains("Gradient"), "{plain}");
    assert!(focused.contains(ring), "{focused}");
}
