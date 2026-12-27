//! Tests of the built-in `notifications` module, the bar indicator, each one run against both the
//! Lua and the Rhai script.

use super::tests::{collect_texts, get_test_env, init_builtin, render_on};
use cranky_config::domain::Config;
use cranky_events::core::PointerButton;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::notifications::{
    DoNotDisturb, NotificationRequest, NotificationsState, Service,
};
use cranky_module_runtime::ports::{AnyModulePort, ScriptArgs, ScriptCtx};
use cranky_primitives::{FunctionName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::{UiAction, VNode};

const ENGINES: [&str; 2] = ["lua", "rhai"];

fn module(engine: &str) -> Box<dyn AnyModulePort> {
    let env = get_test_env();
    init_builtin(&env, ("notifications", engine), ModuleOptions::default())
}

fn state(unread: u32, urgent: u32) -> NotificationsState {
    NotificationsState::new(Service::Available, Vec::new())
        .with_unread(unread)
        .with_urgent(urgent)
}

fn refresh(module: &mut dyn AnyModulePort, state: NotificationsState) {
    let hub = SignalHub::new(Config::default());
    hub.notifications_tx().send_replace(state);
    module.refresh(&hub, &[SignalKind::Notifications]);
}

/// Clicks the item on `DP-1`, which opens or closes its popup.
fn toggle(module: &mut dyn AnyModulePort) {
    let args = ScriptArgs::new(ScriptCtx::click(Some(&MonitorId::new("DP-1"))), &[]);
    module
        .call_function_with_args(&FunctionName::new("toggle_popup"), &args)
        .unwrap();
}

fn tree(module: &dyn AnyModulePort) -> VNode {
    render_on(module, "DP-1")
}

fn texts(tree: &VNode) -> Vec<String> {
    let mut texts = Vec::new();
    collect_texts(tree, &mut texts);
    texts
}

#[test]
fn test_an_unavailable_service_draws_an_empty_root() {
    for engine in ENGINES {
        let mut item = module(engine);
        refresh(item.as_mut(), NotificationsState::default());
        let drawn = tree(item.as_ref());
        assert!(drawn.children().is_empty(), "{engine}");
        assert!(drawn.on_click().is_none(), "{engine}");
    }
}

#[test]
fn test_the_bell_is_alone_with_nothing_unread_and_counts_what_is() {
    for engine in ENGINES {
        for (unread, urgent, expected) in [
            (0, 0, vec!["󰂚"]),
            (3, 0, vec!["󰂚", "3"]),
            (3, 1, vec!["󰂚", "!3"]),
        ] {
            let mut item = module(engine);
            refresh(item.as_mut(), state(unread, urgent));
            assert_eq!(texts(&tree(item.as_ref())), expected, "{engine}");
        }
    }
}

#[test]
fn test_do_not_disturb_crosses_the_bell_out_and_mutes_its_plate() {
    for engine in ENGINES {
        let mut item = module(engine);
        refresh(item.as_mut(), state(3, 0).with_dnd(DoNotDisturb::Active));
        let drawn = tree(item.as_ref());
        assert_eq!(texts(&drawn), ["󰂛", "3"], "{engine}");
        let plate = drawn.children().first().unwrap();
        assert!(
            format!("{:?}", plate.class_names()).contains("muted"),
            "{engine}"
        );
    }
}

#[test]
fn test_the_tooltip_says_the_count_the_urgent_ones_and_do_not_disturb() {
    for engine in ENGINES {
        for (given, expected) in [
            (state(0, 0), "nothing unread. good."),
            (state(3, 0), "3 unread."),
            (state(3, 1), "3 unread. one urgent."),
            (state(3, 2), "3 unread. 2 urgent."),
            (
                state(3, 0).with_dnd(DoNotDisturb::Active),
                "do not disturb. 3 unread.",
            ),
            (
                state(0, 0).with_dnd(DoNotDisturb::Active),
                "do not disturb.",
            ),
        ] {
            let mut item = module(engine);
            refresh(item.as_mut(), given);
            let drawn = tree(item.as_ref());
            let tooltip = format!("{:?}", drawn.tooltip());
            assert!(
                tooltip.contains(&format!("\"{expected}\"")),
                "{engine}: {tooltip}"
            );
        }
    }
}

#[test]
fn test_a_right_click_toggles_do_not_disturb() {
    for engine in ENGINES {
        let mut item = module(engine);
        refresh(item.as_mut(), state(0, 0));
        let drawn = tree(item.as_ref());
        let click = drawn.on_click().unwrap();
        let toggle = UiAction::Notifications(NotificationRequest::ToggleDnd);
        assert_eq!(click.get(PointerButton::Right), Some(&toggle), "{engine}");
    }
}

#[test]
fn test_opening_the_popup_marks_what_is_unread_as_read() {
    for engine in ENGINES {
        let mut item = module(engine);
        refresh(item.as_mut(), state(2, 0));
        assert_eq!(item.take_notification_requests(), [], "{engine}");
        toggle(item.as_mut());
        assert_eq!(
            item.take_notification_requests(),
            [NotificationRequest::MarkRead],
            "{engine}"
        );
        assert!(
            format!("{:?}", tree(item.as_ref())).contains("notifications_list"),
            "{engine}"
        );
    }
}

#[test]
fn test_an_arrival_is_read_while_the_popup_is_open_and_not_once_closed() {
    for engine in ENGINES {
        let mut item = module(engine);
        refresh(item.as_mut(), state(0, 0));
        toggle(item.as_mut());
        assert_eq!(item.take_notification_requests(), [], "{engine}");
        refresh(item.as_mut(), state(1, 0));
        assert_eq!(
            item.take_notification_requests(),
            [NotificationRequest::MarkRead],
            "{engine}"
        );
        toggle(item.as_mut());
        refresh(item.as_mut(), state(1, 0));
        assert_eq!(item.take_notification_requests(), [], "{engine}");
    }
}
