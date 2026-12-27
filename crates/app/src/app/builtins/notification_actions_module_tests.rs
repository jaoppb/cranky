//! Tests of the buttons and the hover class that the built-in `notification_toasts` and
//! `notifications_list` modules give an entry for its app's actions, each one run against both
//! modules in both engines.

use super::tests::{collect_texts, get_test_env, init_builtin, render_on};
use cranky_config::domain::Config;
use cranky_events::core::PointerButton;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::notifications::{
    Invocation, NotificationAction, NotificationItem, NotificationRequest, NotificationsState,
    Service, Toast,
};
use cranky_primitives::ModuleOptions;
use cranky_render::vdom::domain::{UiAction, VNode};

const MODULES: [(&str, &str); 4] = [
    ("notification_toasts", "lua"),
    ("notification_toasts", "rhai"),
    ("notifications_list", "lua"),
    ("notifications_list", "rhai"),
];

/// What `module` draws for one entry offering `actions`, each a key and its label.
fn drawn(module: (&str, &str), actions: &[(&str, &str)]) -> VNode {
    let actions = actions
        .iter()
        .map(|(key, label)| NotificationAction::new((*key).into(), (*label).into()))
        .collect();
    let text = ("mail".to_string(), "hello".to_string(), String::new());
    let item = NotificationItem::new(9, text, 0)
        .with_toast(Toast::Shown)
        .with_actions(actions);
    let hub = SignalHub::new(Config::default());
    let state = NotificationsState::new(Service::Available, vec![item]);
    hub.notifications_tx().send_replace(state);
    let mut built = init_builtin(&get_test_env(), module, ModuleOptions::default());
    built.refresh(&hub, &[SignalKind::Notifications]);
    render_on(built.as_ref(), "DP-1")
}

/// Whether `node` has the class `class`.
fn has_class(node: &VNode, class: &str) -> bool {
    let names = format!("{:?}", node.class_names());
    names.contains(&format!("\"{class}\""))
}

/// The first node under `tree` with the class `class`.
fn find<'a>(tree: &'a VNode, class: &str) -> Option<&'a VNode> {
    if has_class(tree, class) {
        return Some(tree);
    }
    tree.children().iter().find_map(|child| find(child, class))
}

/// The text of each block of the row of actions, none when there is no row.
fn blocks(tree: &VNode) -> Vec<String> {
    let mut texts = Vec::new();
    if let Some(row) = find(tree, "actions") {
        collect_texts(row, &mut texts);
    }
    texts
}

/// What a left click on each block of the row of actions runs.
fn clicks(tree: &VNode) -> Vec<Option<UiAction>> {
    let row = find(tree, "actions").expect("a row");
    let left = |block: &VNode| block.on_click()?.get(PointerButton::Left).cloned();
    row.children().iter().map(left).collect()
}

fn invoke(key: &str) -> UiAction {
    let invocation = Invocation::new(9, key.into());
    UiAction::Notifications(NotificationRequest::Invoke(invocation))
}

#[test]
fn test_an_entry_with_nothing_to_draw_has_no_row() {
    for module in MODULES {
        for actions in [&[][..], &[("default", "Open")], &[("quiet", "")]] {
            let tree = drawn(module, actions);
            assert!(find(&tree, "actions").is_none(), "{module:?} {actions:?}");
        }
    }
}

#[test]
fn test_each_button_runs_its_own_action_in_the_apps_order() {
    let actions = [("reply", "Répondre"), ("read", "Mark as read")];
    for module in MODULES {
        let tree = drawn(module, &actions);
        assert_eq!(
            blocks(&tree),
            ["RÉPONDRE", "MARK\u{a0}AS\u{a0}READ"],
            "{module:?}"
        );
        let expected = [invoke("reply"), invoke("read")].map(Some);
        assert_eq!(clicks(&tree), expected, "{module:?}");
    }
}

#[test]
fn test_three_are_buttons_and_the_rest_are_counted_by_a_block_with_no_click() {
    let actions = ["a", "default", "b", "none", "c", "d", "e"]
        .map(|key| (key, if key == "none" { "" } else { key }));
    for module in MODULES {
        let tree = drawn(module, &actions);
        assert_eq!(blocks(&tree), ["A", "B", "C", "+2"], "{module:?}");
        let mut expected = ["a", "b", "c"].map(|key| Some(invoke(key))).to_vec();
        expected.push(None);
        assert_eq!(clicks(&tree), expected, "{module:?}");
        let row = find(&tree, "actions").expect("a row");
        let more = row.children().last().expect("the count");
        assert!(has_class(more, "disabled"), "{module:?}");
    }
}

#[test]
fn test_only_an_entry_with_a_default_action_reacts_to_the_pointer() {
    for module in MODULES {
        let with = drawn(module, &[("default", "Open")]);
        assert!(find(&with, "actionable").is_some(), "{module:?}");
        let without = drawn(module, &[("reply", "Reply")]);
        assert!(find(&without, "actionable").is_none(), "{module:?}");
    }
}
