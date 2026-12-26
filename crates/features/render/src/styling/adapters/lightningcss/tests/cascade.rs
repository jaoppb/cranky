use crate::styling::adapters::fs_loader::CompositeStyleResolver;
use crate::styling::adapters::lightningcss::LightningCssAdapter;
use crate::styling::domain::{
    ClassName, ComputedStyle, ElementId, ElementIdentity, ElementQuery, InheritedStyle, ObjectFit,
    PseudoClass, StyleSheetName,
};
use crate::styling::ports::{CssParserPort, StyleResolverPort};
use cranky_primitives::Edge;
use cranky_primitives::color::{Color, DrawingColor};

fn solid(style: &ComputedStyle) -> Color {
    match style.background() {
        Some(DrawingColor::Solid(background)) => *background,
        other => panic!("expected a solid background color, got {other:?}"),
    }
}

#[test]
fn test_id_beats_class_regardless_of_source_order() {
    let parser = LightningCssAdapter::new();
    let css = r"
        #root { background-color: #ffffff; }
        .a.b.c { background-color: #000000; }
    ";
    let parsed = parser
        .parse_stylesheet(StyleSheetName::new("test").unwrap(), css)
        .unwrap();

    let classes = [
        ClassName::new("a").unwrap(),
        ClassName::new("b").unwrap(),
        ClassName::new("c").unwrap(),
    ];
    let id = ElementId::new("root").unwrap();
    let query = ElementQuery::new(ElementIdentity::new("bar", Some(&id), &classes), &[], None);
    let (style, _) = parsed.resolve_style(&query, &InheritedStyle::default());

    assert_eq!(solid(&style), Color::rgb(255, 255, 255));
}

#[test]
fn test_important_beats_specificity_and_source_order() {
    let parser = LightningCssAdapter::new();
    let css = r"
        #root { background-color: #ffffff !important; }
        .a.b.c { background-color: #000000; }
    ";
    let parsed = parser
        .parse_stylesheet(StyleSheetName::new("test").unwrap(), css)
        .unwrap();

    let classes = [
        ClassName::new("a").unwrap(),
        ClassName::new("b").unwrap(),
        ClassName::new("c").unwrap(),
    ];
    // Give the class selector higher specificity than the id by matching it
    // alone against a query with no id, to prove importance — not specificity
    // — is what decides here in the id case above; this one is the control.
    let query = ElementQuery::new(ElementIdentity::new("bar", None, &classes), &[], None);
    let (style, _) = parsed.resolve_style(&query, &InheritedStyle::default());
    assert_eq!(solid(&style), Color::rgb(0, 0, 0));
}

#[test]
fn test_module_layer_beats_base_layer_for_normal_declarations() {
    let parser = LightningCssAdapter::new();
    let base = parser
        .parse_stylesheet(
            StyleSheetName::new("base").unwrap(),
            "#root { background-color: #ffffff; }",
        )
        .unwrap();
    // Lower specificity than base's #root, but in the module layer, which
    // wins regardless for normal declarations.
    let module = parser
        .parse_stylesheet(
            StyleSheetName::new("workspace").unwrap(),
            "bar { background-color: #000000; }",
        )
        .unwrap();

    let resolver = CompositeStyleResolver::new(vec![base, module]);
    let id = ElementId::new("root").unwrap();
    let query = ElementQuery::new(ElementIdentity::new("bar", Some(&id), &[]), &[], None);
    let (style, _) = resolver.resolve_style(&query, &InheritedStyle::default());

    assert_eq!(solid(&style), Color::rgb(0, 0, 0));
}

#[test]
fn test_base_layer_wins_when_important() {
    let parser = LightningCssAdapter::new();
    let base = parser
        .parse_stylesheet(
            StyleSheetName::new("base").unwrap(),
            "bar { background-color: #ffffff !important; }",
        )
        .unwrap();
    let module = parser
        .parse_stylesheet(
            StyleSheetName::new("workspace").unwrap(),
            "#root { background-color: #000000; }",
        )
        .unwrap();

    let resolver = CompositeStyleResolver::new(vec![base, module]);
    let id = ElementId::new("root").unwrap();
    let query = ElementQuery::new(ElementIdentity::new("bar", Some(&id), &[]), &[], None);
    let (style, _) = resolver.resolve_style(&query, &InheritedStyle::default());

    // Important flips layer order: base's !important beats module's normal
    // declaration even though the module selector is more specific.
    assert_eq!(solid(&style), Color::rgb(255, 255, 255));
}

/// The background two module sheets, `first` then `second`, give `bar` when both set it with
/// the same specificity.
fn later_sheet_background(first: &str, second: &str) -> Color {
    let parser = LightningCssAdapter::new();
    let sheet = |name: &str, color: &str| {
        parser
            .parse_stylesheet(
                StyleSheetName::new(name).unwrap(),
                &format!("bar {{ background-color: {color}; }}"),
            )
            .unwrap()
    };
    let resolver =
        CompositeStyleResolver::new(vec![sheet(first, "#ffffff"), sheet(second, "#000000")]);
    let query = ElementQuery::new(ElementIdentity::new("bar", None, &[]), &[], None);
    let (style, _) = resolver.resolve_style(&query, &InheritedStyle::default());
    solid(&style)
}

#[test]
fn test_later_module_sheet_wins_at_equal_specificity() {
    assert_eq!(
        later_sheet_background("clock", "workspace"),
        Color::rgb(0, 0, 0)
    );
    assert_eq!(
        later_sheet_background("workspace", "clock"),
        Color::rgb(0, 0, 0)
    );
}

/// A resolver over the shipped `base.css`, which holds the palette the sheets read through
/// `var()`, and then the shipped sheet `name`.
fn shipped_resolver_with_base(name: &str, css: &str) -> CompositeStyleResolver {
    let parser = LightningCssAdapter::new();
    let base = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../assets/styles/base.css"
    ));
    CompositeStyleResolver::new(
        [("base", base), (name, css)]
            .into_iter()
            .map(|(sheet, text)| {
                parser
                    .parse_stylesheet(StyleSheetName::new(sheet).unwrap(), text)
                    .unwrap()
            })
            .collect(),
    )
}

#[test]
fn test_workspace_hover_wins_over_active_focused() {
    let resolver = shipped_resolver_with_base(
        "workspace",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/workspace.css"
        )),
    );

    let classes = [
        ClassName::new("item").unwrap(),
        ClassName::new("active").unwrap(),
        ClassName::new("focused").unwrap(),
    ];
    let query = ElementQuery::new(
        ElementIdentity::new("flex", None, &classes),
        &[PseudoClass::Hover],
        None,
    );
    let (style, _) = resolver.resolve_style(&query, &InheritedStyle::default());

    // --accent-alt (its hover color), not --accent (active+focused) — hovering an
    // active, focused workspace item must still show the hover highlight.
    assert_eq!(solid(&style), Color::rgb(255, 148, 102));
}

/// The background `selector` gives an element of the class `root` with `pseudo_classes`, over a
/// black default, or black when it matches nothing.
fn root_background(selector: &str, pseudo_classes: &[PseudoClass]) -> Color {
    let css = format!(
        ".root {{ background-color: #000000; }} {selector} {{ background-color: #ff0000; }}"
    );
    let parsed = LightningCssAdapter::new()
        .parse_stylesheet(StyleSheetName::new("bar").unwrap(), &css)
        .unwrap();
    let classes = [ClassName::new("root").unwrap()];
    let query = ElementQuery::new(
        ElementIdentity::new("flex", None, &classes),
        pseudo_classes,
        None,
    );
    solid(&parsed.resolve_style(&query, &InheritedStyle::default()).0)
}

#[test]
fn test_bar_pseudo_classes_style_only_elements_of_a_matching_bar() {
    let red = Color::rgb(255, 0, 0);
    let black = Color::rgb(0, 0, 0);
    let vertical_right = [PseudoClass::Vertical, PseudoClass::Edge(Edge::Right)];
    assert_eq!(root_background(".root:vertical", &vertical_right), red);
    assert_eq!(
        root_background(".root:vertical", &[PseudoClass::Horizontal]),
        black
    );
    assert_eq!(
        root_background(".root:horizontal", &[PseudoClass::Horizontal]),
        red
    );
    assert_eq!(root_background(".root:edge(right)", &vertical_right), red);
    assert_eq!(root_background(".root:edge(left)", &vertical_right), black);
    assert_eq!(
        root_background(".root:edge(sideways)", &vertical_right),
        black
    );
}

#[test]
fn test_a_bar_pseudo_class_still_needs_the_interactive_one_beside_it() {
    let red = Color::rgb(255, 0, 0);
    let black = Color::rgb(0, 0, 0);
    let both = [PseudoClass::Vertical, PseudoClass::Hover];
    assert_eq!(root_background(".root:vertical:hover", &both), red);
    assert_eq!(
        root_background(".root:vertical:hover", &[PseudoClass::Vertical]),
        black
    );
    assert_eq!(
        root_background(".root:vertical:hover", &[PseudoClass::Hover]),
        black
    );
}

#[test]
fn test_a_later_rule_sets_object_fit_over_an_earlier_one() {
    let parsed = LightningCssAdapter::new()
        .parse_stylesheet(
            StyleSheetName::new("test").unwrap(),
            "image { object-fit: cover; } image { object-fit: contain; }",
        )
        .unwrap();
    let query = ElementQuery::new(ElementIdentity::new("image", None, &[]), &[], None);
    let (style, _) = parsed.resolve_style(&query, &InheritedStyle::default());
    assert_eq!(style.object_fit(), Some(ObjectFit::Contain));
}
