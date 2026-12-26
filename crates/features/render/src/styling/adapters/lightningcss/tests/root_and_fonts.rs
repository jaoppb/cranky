//! `:root`, the built-in `--font-family` token every tree starts from, `font-family` with
//! CSS-wide keywords, and the families a sheet names.
use super::support::parse;
use crate::layout_engine::domain::StyledNode;
use crate::styling::adapters::fs_loader::CompositeStyleResolver;
use crate::styling::domain::{ClassNameList, ElementId};
use crate::vdom::domain::styling_bridge::StylePass;
use crate::vdom::domain::{
    ElementSelectors, Interactions, PanelSpec, PopupSpec, TextContent, VNode,
};
use cranky_config::domain::FontFamily;

const BASE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../assets/styles/base.css"
));

const DEFAULT: &str = "MartianMono Nerd Font Mono";

fn selectors(class: &str) -> ElementSelectors {
    ElementSelectors::new(
        Some(ClassNameList::parse(class).unwrap()),
        Some(ElementId::new(class).unwrap()),
    )
}

fn text(class: &str) -> VNode {
    VNode::new_text(
        TextContent::new("x".to_string()),
        selectors(class),
        Interactions::default(),
    )
}

/// A `.root` over a `.container` holding a text, with a tooltip, a popup and a panel whose
/// text sits under a `.card`.
fn tree() -> VNode {
    let card = || {
        VNode::new_flex(
            vec![text("label")],
            selectors("card"),
            Interactions::default(),
        )
    };
    let container = VNode::new_flex(
        vec![text("label")],
        selectors("container"),
        Interactions::default(),
    );
    VNode::new_flex(
        vec![container],
        selectors("root"),
        Interactions::new(None, None, Some(Box::new(card()))),
    )
    .with_popup(PopupSpec::new(Box::new(card())))
    .with_panel(PanelSpec::new(Box::new(card())))
}

/// The styled `tree()` under `base` and the module sheet `module`.
fn styled(base: &str, module: &str) -> StyledNode {
    let resolver = CompositeStyleResolver::new(vec![parse("base", base), parse("module", module)]);
    tree().resolve_styles(&StylePass::for_main_bar(&resolver))
}

/// The family of every text under `node`, floating contents left out.
fn families(node: &StyledNode) -> Vec<Option<String>> {
    match node {
        StyledNode::Flex { children, .. } => children.iter().flat_map(families).collect(),
        _ => vec![
            node.style()
                .font_family()
                .map(|family| family.as_str().to_string()),
        ],
    }
}

/// The families of the module's own text and of its tooltip's, popup's and panel's.
fn all_families(root: &StyledNode) -> [Vec<Option<String>>; 4] {
    [
        families(root),
        families(root.tooltip().unwrap()),
        families(root.popup().unwrap().content()),
        families(root.panel().unwrap().content()),
    ]
}

fn each(name: Option<&str>) -> [Vec<Option<String>>; 4] {
    [(); 4].map(|()| vec![name.map(str::to_string)])
}

/// `base.css` with the token's value replaced by `value`.
fn base_with_token(value: &str) -> String {
    let changed = BASE.replace(&format!("\"{DEFAULT}\""), value);
    assert_ne!(changed, BASE);
    changed
}

#[test]
fn test_text_of_a_module_tooltip_popup_and_panel_takes_the_built_in_font() {
    assert_eq!(all_families(&styled(BASE, "")), each(Some(DEFAULT)));
}

#[test]
fn test_another_token_in_base_changes_every_tree() {
    let base = base_with_token("\"Iosevka\"");
    assert_eq!(all_families(&styled(&base, "")), each(Some("Iosevka")));
}

#[test]
fn test_font_family_on_a_container_reaches_the_text_below_it() {
    let root = styled(BASE, ".container, .card { font-family: \"Hack\"; }");
    assert_eq!(all_families(&root), each(Some("Hack")));
}

/// `:root` and a class have the same specificity; the module layer decides.
#[test]
fn test_a_module_root_class_rule_beats_the_base_root_rule() {
    let root = styled(BASE, ".root { font-family: \"Hack\"; }");
    assert_eq!(families(&root), [Some("Hack".to_string())]);
}

#[test]
fn test_the_token_is_read_where_the_tree_starts() {
    let on_root = styled(BASE, ".root { --font-family: \"Hack\"; }");
    assert_eq!(families(&on_root), [Some("Hack".to_string())]);
    let nested = styled(BASE, ".container { --font-family: \"Hack\"; }");
    assert_eq!(families(&nested), [Some(DEFAULT.to_string())]);
}

/// Without the token nothing names a family, and the painter's default is generic monospace.
#[test]
fn test_an_undeclared_token_leaves_every_tree_without_a_family() {
    let without = BASE.replace(&format!("--font-family: \"{DEFAULT}\";"), "");
    assert_ne!(without, BASE);
    assert_eq!(all_families(&styled(&without, "")), each(None));
}

#[test]
fn test_root_does_not_match_below_the_top_element() {
    let sheet = ".label:root { font-family: \"Hack\"; } :root .label { color: #ff0000; }";
    let root = styled("", sheet);
    assert_eq!(all_families(&root), each(None));
}

#[test]
fn test_font_family_keywords_are_not_family_names() {
    for (value, expected) in [
        ("inherit", Some(DEFAULT)),
        ("unset", Some(DEFAULT)),
        ("initial", None),
        ("\"inherit\"", Some("inherit")),
    ] {
        for sheet in [
            format!(".container {{ font-family: {value}; }}"),
            format!(".container {{ --f: {value}; font-family: var(--f); }}"),
        ] {
            let root = styled(BASE, &sheet);
            assert_eq!(families(&root), [expected.map(str::to_string)], "{sheet}");
        }
    }
}

#[test]
fn test_a_sheet_lists_the_families_it_names() {
    let sheet = parse(
        "module",
        ".a { --font-family: 'Token', serif; }
         .b { font-family: \"Written\", monospace !important; }
         .c { font-family: Sans-Serif; } .d { font-family: inherit; }
         .e { font-family: var(--font-family); } .f { --font-family: var(--other); }
         .g { --font-family: initial; }",
    );
    let named: Vec<&str> = sheet
        .named_font_families()
        .iter()
        .map(FontFamily::as_str)
        .collect();
    assert_eq!(named, ["Token", "Written"]);
}
