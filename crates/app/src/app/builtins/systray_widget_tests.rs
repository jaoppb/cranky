//! Tests of the built-in systray widget in a vertical bar, run against the Lua and the Rhai
//! script so the two stay mirrored.

use super::calendar_widget_tests::{collect_classes, has_rule};
use super::tests::collect_texts;
use super::vertical_bar_helper_tests::{init_in_bar, render_in_bar, vertical_bar};
use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use cranky_events::state::systray::{
    SystrayTooltip, SystrayTooltipDescription, SystrayTooltipTitle,
};
use cranky_module_runtime::ports::BarView;
use cranky_primitives::{BarName, Edge, ModuleOptions};
use cranky_render::vdom::domain::{KeyedTree, VNode};

/// A hub with one tray item titled `Chat`.
fn hub_with_chat_item() -> SignalHub {
    hub_with_chat_item_tooltip(None)
}

/// A hub with one tray item titled `Chat` that reports `tooltip`.
fn hub_with_chat_item_tooltip(tooltip: Option<SystrayTooltip>) -> SignalHub {
    use cranky_events::state::systray::{
        CreateSystrayItemCommand, Destination, ObjectPath, SystrayAddress, SystrayItem,
        SystrayItemParams, SystrayState, Title,
    };
    let address = SystrayAddress::new(Destination::new(":1.1"), ObjectPath::new("/item"));
    let command = CreateSystrayItemCommand::new(SystrayItemParams::new(
        address.id(),
        address,
        Title::new("Chat"),
    ))
    .with_tooltip(tooltip);
    let item = SystrayItem::new(command);
    let hub = SignalHub::new(Config::default());
    let items = std::collections::BTreeMap::from([(item.id().clone(), item)]);
    hub.systray_tx().send(SystrayState::new(items)).unwrap();
    hub
}

/// What the systray of `engine` renders in `bar` over `hub`.
fn render_systray(engine: &str, hub: &SignalHub, bar: &BarView) -> VNode {
    let mut module = init_in_bar(("systray", engine), ModuleOptions::default(), bar);
    let signals = module.subscriptions().to_vec();
    module.refresh(hub, &signals);
    render_in_bar(module.as_ref(), bar)
}

/// The texts of `tree` in order.
fn texts(tree: &VNode) -> Vec<String> {
    let mut texts = Vec::new();
    collect_texts(tree, &mut texts);
    texts
}

/// The tag and classes of `tree` and of everything under it, ignoring the ids the nodes are given
/// on every render.
fn shape(tree: &VNode) -> String {
    let kids: Vec<_> = tree.children().iter().map(shape).collect();
    format!(
        "{:?}.{:?}.{:?}.{kids:?}",
        tree.tag(),
        tree.class_names(),
        tree.node_key()
    )
}

/// The tree of a vertical bar is the one of a
/// horizontal bar, so the layout comes from the stylesheet alone and a click still reaches the
/// item.
#[test]
fn test_the_vertical_and_the_horizontal_tree_of_the_systray_are_the_same() {
    let hub = hub_with_chat_item();
    let top = BarView::new(BarName::new("top").unwrap(), Edge::Top, 30);
    let horizontal = render_systray("lua", &hub, &top);
    assert_eq!(texts(&horizontal), ["Chat"]);
    assert_eq!(horizontal.children().len(), 1);
    for edge in [Edge::Left, Edge::Right] {
        let vertical = render_systray("lua", &hub, &vertical_bar(edge));
        assert_eq!(texts(&vertical), texts(&horizontal), "{edge:?}");
        assert_eq!(shape(&vertical), shape(&horizontal), "{edge:?}");
    }
}

/// Lua and Rhai render the same empty-state tree in a vertical bar.
#[test]
fn test_the_lua_and_the_rhai_systray_render_the_same_tree_in_a_vertical_bar() {
    let hub = SignalHub::new(Config::default());
    for edge in [Edge::Left, Edge::Right] {
        let bar = vertical_bar(edge);
        let lua = render_systray("lua", &hub, &bar);
        let rhai = render_systray("rhai", &hub, &bar);
        assert_eq!(texts(&lua), texts(&rhai), "{edge:?}");
        assert_eq!(shape(&lua), shape(&rhai), "{edge:?}");
    }
}

/// Lua and Rhai render the same tree, with the item's title, for a tray item in any bar.
#[test]
fn test_the_lua_and_the_rhai_systray_render_the_same_tree_with_items() {
    let hub = hub_with_chat_item();
    let top = BarView::new(BarName::new("top").unwrap(), Edge::Top, 30);
    for bar in [top, vertical_bar(Edge::Left), vertical_bar(Edge::Right)] {
        let lua = render_systray("lua", &hub, &bar);
        let rhai = render_systray("rhai", &hub, &bar);
        assert_eq!(texts(&rhai), ["Chat"]);
        assert_eq!(texts(&lua), texts(&rhai));
        assert_eq!(shape(&lua), shape(&rhai));
    }
}

/// The text of the rule that follows `selector` in the shipped `systray.css`.
fn rule_after(selector: &str) -> String {
    let css = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/styles/systray.css"
    ));
    let (_, rest) = css.split_once(selector).unwrap();
    rest.split('}').next().unwrap().to_string()
}

/// The shipped stylesheet stacks the icons and hides the titles in a vertical bar only.
#[test]
fn test_the_systray_stylesheet_stacks_icons_and_hides_titles_only_in_a_vertical_bar() {
    let container = rule_after(".container:vertical");
    assert!(container.contains("flex-direction: column"), "{container}");
    let title = rule_after(".title:vertical");
    assert!(title.contains("display: none"), "{title}");
    let css = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/styles/systray.css"
    ));
    let plain = css.split(".container:vertical").next().unwrap();
    assert!(!plain.contains("display: none"), "{plain}");
    assert!(!plain.contains("flex-direction"), "{plain}");
}

/// The systray stylesheet, as shipped.
const SYSTRAY_CSS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/styles/systray.css"
));

/// The base stylesheet every module inherits, as shipped.
const BASE_CSS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/styles/base.css"
));

/// Every class the systray of Lua and Rhai emits in an empty tray, with an item that has only a
/// title and with one that has a title and a description.
fn emitted_classes() -> std::collections::BTreeSet<String> {
    let described = SystrayTooltip::new(
        None,
        SystrayTooltipTitle::new("Chat"),
        SystrayTooltipDescription::new("3 unread"),
    );
    let hubs = [
        SignalHub::new(Config::default()),
        hub_with_chat_item(),
        hub_with_chat_item_tooltip(Some(described)),
    ];
    let top = BarView::new(BarName::new("top").unwrap(), Edge::Top, 30);
    let mut all = std::collections::BTreeSet::new();
    for engine in ["lua", "rhai"] {
        for hub in &hubs {
            collect_classes(&render_systray(engine, hub, &top), &mut all);
        }
    }
    all
}

/// Every class the systray emits is targeted by the systray sheet or the base one, and the
/// tooltip's title and description are told apart.
#[test]
fn test_every_class_the_systray_emits_is_targeted_by_a_built_in_sheet() {
    let all = emitted_classes();
    for expected in ["tooltip-title", "tooltip-desc", "tooltip", "item", "title"] {
        assert!(
            all.contains(expected),
            "{expected} is never emitted: {all:?}"
        );
    }
    for class in &all {
        let selector = format!(".{class}");
        assert!(
            has_rule(SYSTRAY_CSS, &selector) || has_rule(BASE_CSS, &selector),
            "no built-in sheet targets {selector}"
        );
    }
}
