//! Tests of the built-in systray module in a vertical bar, run against the Lua and the Rhai
//! script so the two stay mirrored.

use super::calendar_module_tests::{collect_classes, has_rule};
use super::tests::{collect_texts, find_builtin, get_test_env, render_on};
use super::vertical_bar_helper_tests::{init_in_bar, render_in_bar, vertical_bar};
use cranky_config::domain::{Config, EngineId, EngineSelection, ModuleConfig};
use cranky_events::signals::SignalHub;
use cranky_events::state::systray::{
    SystrayTooltip, SystrayTooltipDescription, SystrayTooltipTitle,
};
use cranky_module_runtime::ports::BarView;
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{BarName, DynamicValue, Edge, ModuleName, ModuleOptions};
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
    for engine in ["lua", "rhai"] {
        let horizontal = render_systray(engine, &hub, &top);
        assert_eq!(texts(&horizontal), ["Chat"], "{engine}");
        assert_eq!(horizontal.children().len(), 1, "{engine}");
        for edge in [Edge::Left, Edge::Right] {
            let vertical = render_systray(engine, &hub, &vertical_bar(edge));
            assert_eq!(texts(&vertical), texts(&horizontal), "{engine} {edge:?}");
            assert_eq!(shape(&vertical), shape(&horizontal), "{engine} {edge:?}");
        }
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

/// A vertical bar has room for one character: an empty tray shows a dash for the built-in label
/// and the first character of a label of the user's, keeping its tooltip (#551).
#[test]
fn test_an_empty_tray_in_a_vertical_bar_shows_one_character_lua_and_rhai() {
    let hub = SignalHub::new(Config::default());
    let bar = vertical_bar(Edge::Left);
    let custom = DynamicValue::String("éteint".to_string());
    for engine in ["lua", "rhai"] {
        let plain = render_systray(engine, &hub, &bar);
        assert_eq!(texts(&plain), ["–"], "{engine}");
        assert!(plain.tooltip().is_some(), "{engine}");
        let own = render_in_vertical(engine, &hub, ("empty_label", custom.clone()));
        assert_eq!(texts(&own), ["é"], "{engine}");
    }
}

/// With icons off a vertical bar shows each title's first character, under a class its sheet
/// does not hide (#551).
#[test]
fn test_titles_only_in_a_vertical_bar_show_first_characters_lua_and_rhai() {
    let hub = hub_with_titles(&["Chat", "Updates"]);
    for engine in ["lua", "rhai"] {
        let tree = render_in_vertical(engine, &hub, ("show_icons", DynamicValue::Bool(false)));
        assert_eq!(texts(&tree), ["C", "U"], "{engine}");
        let parts = item_parts(&tree).concat().join(",");
        assert!(parts.contains("initial"), "{engine}: {parts}");
        assert!(!parts.contains("title"), "{engine}: {parts}");
    }
}

/// What the systray of `engine` renders on a vertical bar over `hub`, configured with the option
/// `key` set to `value`.
fn render_in_vertical(engine: &str, hub: &SignalHub, (key, value): (&str, DynamicValue)) -> VNode {
    let bar = vertical_bar(Edge::Left);
    let options = ModuleOptions::new(std::collections::HashMap::from([(key.to_string(), value)]));
    let mut module = init_in_bar(("systray", engine), options, &bar);
    let signals = module.subscriptions().to_vec();
    module.refresh(hub, &signals);
    render_in_bar(module.as_ref(), &bar)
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

/// A hub with one tray item per title in `titles`, listed in that order.
fn hub_with_titles(titles: &[&str]) -> SignalHub {
    use cranky_events::state::systray::{
        CreateSystrayItemCommand, Destination, ObjectPath, SystrayAddress, SystrayItem,
        SystrayItemParams, SystrayState, Title,
    };
    let items = titles
        .iter()
        .enumerate()
        .map(|(index, title)| {
            let destination = Destination::new(format!(":1.{index}"));
            let address = SystrayAddress::new(destination, ObjectPath::new("/item"));
            let params = SystrayItemParams::new(address.id(), address, Title::new(*title));
            let item = SystrayItem::new(CreateSystrayItemCommand::new(params));
            (item.id().clone(), item)
        })
        .collect();
    let hub = SignalHub::new(Config::default());
    hub.systray_tx().send(SystrayState::new(items)).unwrap();
    hub
}

/// What the systray of `engine` renders on a top bar over `hub`, configured with the option
/// `key` set to `value`.
fn render_with_option(engine: &str, hub: &SignalHub, (key, value): (&str, DynamicValue)) -> VNode {
    let bar = BarView::new(BarName::new("top").unwrap(), Edge::Top, 30);
    let options = ModuleOptions::new(std::collections::HashMap::from([(key.to_string(), value)]));
    let mut module = init_in_bar(("systray", engine), options, &bar);
    let signals = module.subscriptions().to_vec();
    module.refresh(hub, &signals);
    render_in_bar(module.as_ref(), &bar)
}

/// The classes of each child of each item of `tree`.
fn item_parts(tree: &VNode) -> Vec<Vec<String>> {
    tree.children()
        .iter()
        .map(|item| {
            item.children()
                .iter()
                .map(|part| format!("{:?}", part.class_names()))
                .collect()
        })
        .collect()
}

#[test]
fn test_the_systray_max_items_option_keeps_only_the_first_items_lua_and_rhai() {
    let hub = hub_with_titles(&["One", "Two", "Three"]);
    for engine in ["lua", "rhai"] {
        let capped = render_with_option(engine, &hub, ("max_items", DynamicValue::Number(2.0)));
        assert_eq!(texts(&capped), ["One", "Two"], "{engine}");
        let roomy = render_with_option(engine, &hub, ("max_items", DynamicValue::Number(5.0)));
        assert_eq!(texts(&roomy), ["One", "Two", "Three"], "{engine}");
    }
}

#[test]
fn test_the_systray_shows_at_most_six_items_by_default_lua_and_rhai() {
    let hub = hub_with_titles(&["1", "2", "3", "4", "5", "6", "7", "8"]);
    for engine in ["lua", "rhai"] {
        let bar = BarView::new(BarName::new("top").unwrap(), Edge::Top, 30);
        let tree = render_systray(engine, &hub, &bar);
        assert_eq!(texts(&tree), ["1", "2", "3", "4", "5", "6"], "{engine}");
    }
}

#[test]
fn test_the_systray_show_icons_option_drops_the_icons_lua_and_rhai() {
    let hub = hub_with_chat_item();
    for engine in ["lua", "rhai"] {
        let shown = render_with_option(engine, &hub, ("show_icons", DynamicValue::Bool(true)));
        let [parts] = item_parts(&shown).try_into().unwrap();
        assert_eq!(parts.len(), 2, "{engine}: {parts:?}");
        assert!(parts[0].contains("icon-placeholder"), "{engine}: {parts:?}");
        let hidden = render_with_option(engine, &hub, ("show_icons", DynamicValue::Bool(false)));
        let [parts] = item_parts(&hidden).try_into().unwrap();
        assert_eq!(parts.len(), 1, "{engine}: {parts:?}");
        assert_eq!(texts(&hidden), ["Chat"], "{engine}");
    }
}

#[test]
fn test_the_systray_show_titles_option_drops_the_titles_lua_and_rhai() {
    let hub = hub_with_chat_item();
    for engine in ["lua", "rhai"] {
        let shown = render_with_option(engine, &hub, ("show_titles", DynamicValue::Bool(true)));
        assert_eq!(texts(&shown), ["Chat"], "{engine}");
        let hidden = render_with_option(engine, &hub, ("show_titles", DynamicValue::Bool(false)));
        assert!(texts(&hidden).is_empty(), "{engine}: {:?}", texts(&hidden));
        let [parts] = item_parts(&hidden).try_into().unwrap();
        assert_eq!(parts.len(), 1, "{engine}: {parts:?}");
    }
}

#[test]
fn test_the_systray_empty_label_option_replaces_the_empty_text_lua_and_rhai() {
    let hub = SignalHub::new(Config::default());
    for engine in ["lua", "rhai"] {
        let default = render_with_option(engine, &hub, ("unrelated", DynamicValue::Null));
        assert_eq!(texts(&default)[0], "no tray items", "{engine}");
        let label = DynamicValue::String("nothing here".to_string());
        let custom = render_with_option(engine, &hub, ("empty_label", label));
        assert_eq!(texts(&custom)[0], "nothing here", "{engine}");
    }
}

/// A left click asks the item for its `Primary` action and a right click for its `ContextMenu`,
/// each addressed to the item's own id.
#[test]
fn test_the_systray_clicks_ask_the_item_for_primary_and_context_menu_lua_and_rhai() {
    use cranky_events::core::PointerButton;
    use cranky_events::state::systray::{SystrayActionName, SystrayId};
    use cranky_render::vdom::domain::UiAction;
    let hub = hub_with_titles(&["One", "Two"]);
    let bar = BarView::new(BarName::new("top").unwrap(), Edge::Top, 30);
    for engine in ["lua", "rhai"] {
        let tree = render_systray(engine, &hub, &bar);
        for (item, address) in tree.children().iter().zip([":1.0/item", ":1.1/item"]) {
            let handlers = item.on_click().expect("a click handler on the item");
            let ask = |action| UiAction::SystrayAction {
                id: SystrayId::new(address),
                action,
                pos: None,
            };
            let left = handlers.get(PointerButton::Left);
            assert_eq!(left, Some(&ask(SystrayActionName::Primary)), "{engine}");
            let right = handlers.get(PointerButton::Right);
            assert_eq!(
                right,
                Some(&ask(SystrayActionName::ContextMenu)),
                "{engine}"
            );
            assert_eq!(handlers.get(PointerButton::Middle), None, "{engine}");
        }
    }
}

#[test]
fn test_the_empty_tray_tooltip_has_its_remark_only_when_remarks_are_on() {
    use cranky_config::domain::{Remarks, Wording};
    let shown = Wording::default();
    for (wording, expected) in [
        (shown, "no tray items. nobody wants anything."),
        (shown.with_remarks(Remarks::Hidden), "no tray items."),
    ] {
        for engine in ["lua", "rhai"] {
            let tree = render_empty_tray(engine, wording);
            let tooltip = tree.tooltip().expect("a tooltip");
            assert_eq!(texts(tooltip), [expected], "{engine}");
            assert_eq!(texts(&tree), ["no tray items"], "{engine}");
        }
    }
}

/// What the systray of `engine` renders with no item, under `wording`.
fn render_empty_tray(engine: &str, wording: cranky_config::domain::Wording) -> VNode {
    let env = get_test_env();
    let config = Config::default().with_wording(wording);
    let mut module = find_builtin(&env, "systray", engine);
    let options = ModuleConfig::new(ModuleName::new("systray"), ModuleOptions::default())
        .with_engine(EngineSelection::Explicit(EngineId::new(engine)));
    module.init_in_main_bar(&options, &config).unwrap();
    let signals = module.subscriptions().to_vec();
    module.refresh(&SignalHub::new(config), &signals);
    render_on(module.as_ref(), "DP-1")
}
