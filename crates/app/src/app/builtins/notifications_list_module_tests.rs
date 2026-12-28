//! Tests of the built-in `notifications_list` module, each one run against both the Lua and the
//! Rhai script.

use super::tests::{collect_images, collect_texts, get_test_env, init_builtin, render_on};
use cranky_config::domain::{Config, Visibility};
use cranky_events::core::PointerButton;
use cranky_events::signals::{BarSite, BarState, BarStatesMap, SignalHub, SignalKind};
use cranky_events::state::notifications::{
    DoNotDisturb, Invocation, NotificationAction, NotificationItem, NotificationRequest,
    NotificationsState, Service, Urgency,
};
use cranky_module_runtime::ports::AnyModulePort;
use cranky_primitives::{BarName, DynamicValue, ModuleOptions, MonitorId};
use cranky_render::vdom::adapters::differ::DefaultVdomDiffAdapter;
use cranky_render::vdom::domain::{UiAction, VNode};
use cranky_render::vdom::ports::VdomDiffPort;
use cranky_test_utils::capture_logs;
use std::collections::HashMap;

const ENGINES: [&str; 2] = ["lua", "rhai"];
/// 1970-01-02 12:00 UTC, the time every test reads.
const NOW: i64 = 129_600;
const CLOSE: &str = "󰅖";

fn module(engine: &str, options: &[(&str, DynamicValue)]) -> Box<dyn AnyModulePort> {
    let options: HashMap<String, DynamicValue> = options
        .iter()
        .map(|(key, value)| ((*key).to_string(), value.clone()))
        .collect();
    let env = get_test_env();
    init_builtin(
        &env,
        ("notifications_list", engine),
        ModuleOptions::new(options),
    )
}

fn item(id: u32) -> NotificationItem {
    let text = ("mail".to_string(), format!("n{id}"), String::new());
    NotificationItem::new(id, text, NOW.saturating_sub(120))
}

fn available(items: Vec<NotificationItem>) -> NotificationsState {
    NotificationsState::new(Service::Available, items)
}

/// Refreshes `module` with `state`, the surface it sits on shown or not.
fn refresh(module: &mut dyn AnyModulePort, state: NotificationsState, visibility: Visibility) {
    let hub = SignalHub::new(Config::default());
    hub.notifications_tx().send_replace(state);
    let site = BarSite::new(BarName::new("main").unwrap(), MonitorId::new("DP-1"));
    let states: BarStatesMap = std::iter::once((site, BarState::new(visibility))).collect();
    hub.bars_tx().send_replace(states);
    hub.time_tx().send_replace(cranky_time::LocalTime::utc(NOW));
    module.refresh(
        &hub,
        &[
            SignalKind::Notifications,
            SignalKind::Bars,
            SignalKind::Time,
        ],
    );
}

fn show(module: &mut dyn AnyModulePort, state: NotificationsState) -> VNode {
    refresh(module, state, Visibility::Hidden);
    render_on(module, "DP-1")
}

fn texts(tree: &VNode) -> Vec<String> {
    let mut texts = Vec::new();
    collect_texts(tree, &mut texts);
    texts
}

/// The node under `tree` whose text is `text`.
fn find<'a>(tree: &'a VNode, text: &str) -> Option<&'a VNode> {
    if texts(tree) == [text] && tree.children().is_empty() {
        return Some(tree);
    }
    tree.children().iter().find_map(|child| find(child, text))
}

fn action(tree: &VNode, text: &str, button: PointerButton) -> Option<UiAction> {
    find(tree, text)?.on_click()?.get(button).cloned()
}

#[test]
fn test_an_unavailable_service_draws_an_empty_root() {
    for engine in ENGINES {
        let mut list = module(engine, &[]);
        let drawn = show(list.as_mut(), NotificationsState::default());
        assert!(drawn.children().is_empty(), "{engine}");
    }
}

#[test]
fn test_an_empty_list_keeps_its_header_and_says_so() {
    for engine in ENGINES {
        let mut list = module(engine, &[]);
        let drawn = show(list.as_mut(), available(Vec::new()));
        assert_eq!(
            texts(&drawn),
            ["NOTIFICATIONS", "DND", "CLEAR", "no notifications. good."],
            "{engine}"
        );
        assert_eq!(
            action(&drawn, "CLEAR", PointerButton::Left),
            None,
            "{engine}"
        );
    }
}

/// The rows of the list, under its header.
fn rows(tree: &VNode) -> &[VNode] {
    tree.children().get(1).expect("the rows").children()
}

fn first_entry(tree: &VNode) -> &VNode {
    rows(tree).first().expect("an entry")
}

#[test]
fn test_the_entries_and_the_count_of_the_rest_are_rows_of_one_card() {
    for engine in ENGINES {
        let mut list = module(engine, &[("limit", DynamicValue::Number(2.0))]);
        let drawn = show(list.as_mut(), available((1..=3).map(item).collect()));
        assert_eq!(drawn.children().len(), 2, "{engine}");
        assert_eq!(rows(&drawn).len(), 3, "{engine}");
        for row in rows(&drawn) {
            let classes = format!("{:?}", row.class_names());
            assert!(!classes.contains("card"), "{engine}: {classes}");
        }
    }
}

/// The texts of the card of the entry `n<id>`, arrived two minutes before the time read.
fn card_texts(id: u32, count: Option<&str>) -> Vec<String> {
    let mut texts = vec!["MAIL".to_string()];
    texts.extend(count.map(str::to_string));
    texts.extend(["11:58", CLOSE].map(str::to_string));
    texts.push(format!("n{id}"));
    texts
}

#[test]
fn test_entries_are_drawn_newest_first_with_their_time_and_count() {
    let expected = [
        ["NOTIFICATIONS", "DND", "CLEAR"]
            .map(str::to_string)
            .to_vec(),
        card_texts(3, None),
        card_texts(2, Some("x3")),
        card_texts(1, None),
    ]
    .concat();
    for engine in ENGINES {
        let mut list = module(engine, &[]);
        let items = vec![item(3), item(2).with_count(3), item(1).with_value(40)];
        let drawn = show(list.as_mut(), available(items));
        assert_eq!(texts(&drawn), expected, "{engine}");
        assert!(format!("{drawn:?}").contains("Progress"), "{engine}");
    }
}

#[test]
fn test_fifty_entries_show_the_limit_and_count_the_rest() {
    for engine in ENGINES {
        for (limit, shown, more) in [(None, 5, "+45 more"), (Some(2.0), 2, "+48 more")] {
            let options: Vec<_> = limit
                .map(|limit| ("limit", DynamicValue::Number(limit)))
                .into_iter()
                .collect();
            let mut list = module(engine, &options);
            let drawn = show(list.as_mut(), available((1..=50).map(item).collect()));
            let drawn = texts(&drawn);
            let closes = drawn.iter().filter(|text| *text == CLOSE).count();
            assert_eq!(closes, shown, "{engine}");
            assert_eq!(drawn.last().map(String::as_str), Some(more), "{engine}");
        }
    }
}

/// What the differ logs when `old` is redrawn as `new`.
fn redraw_logs(old: &VNode, new: &VNode) -> String {
    capture_logs(|| {
        DefaultVdomDiffAdapter::new().diff(Some(old), new);
    })
}

#[test]
fn test_a_redraw_over_the_limit_logs_no_warning() {
    for engine in ENGINES {
        let mut list = module(engine, &[("limit", DynamicValue::Number(2.0))]);
        let old = show(list.as_mut(), available((1..=3).map(item).collect()));
        let new = show(list.as_mut(), available((1..=4).map(item).collect()));
        let logs = redraw_logs(&old, &new);
        assert!(!logs.contains("WARN"), "{engine}: {logs}");
    }
}

#[test]
fn test_emptying_and_filling_the_list_logs_no_warning() {
    for engine in ENGINES {
        let mut list = module(engine, &[]);
        let full = show(list.as_mut(), available((1..=2).map(item).collect()));
        let empty = show(list.as_mut(), available(Vec::new()));
        for (old, new) in [(&full, &empty), (&empty, &full)] {
            let logs = redraw_logs(old, new);
            assert!(!logs.contains("WARN"), "{engine}: {logs}");
        }
    }
}

#[test]
fn test_a_critical_entry_says_so_and_has_its_class() {
    for engine in ENGINES {
        let mut list = module(engine, &[]);
        let critical = item(1).with_urgency(Urgency::Critical);
        let drawn = show(list.as_mut(), available(vec![critical]));
        assert!(
            texts(&drawn).contains(&"! URGENT · MAIL".to_string()),
            "{engine}"
        );
        let card = first_entry(&drawn);
        assert!(
            format!("{:?}", card.class_names()).contains("critical"),
            "{engine}"
        );
    }
}

#[test]
fn test_do_not_disturb_says_it_is_on() {
    for engine in ENGINES {
        let mut list = module(engine, &[]);
        let state = available(Vec::new()).with_dnd(DoNotDisturb::Active);
        let drawn = show(list.as_mut(), state);
        let toggle = UiAction::Notifications(NotificationRequest::ToggleDnd);
        assert_eq!(
            action(&drawn, "DND ON", PointerButton::Left),
            Some(toggle),
            "{engine}"
        );
    }
}

#[test]
fn test_the_close_chip_and_a_right_click_dismiss_and_clear_removes_all() {
    for engine in ENGINES {
        let mut list = module(engine, &[]);
        let drawn = show(list.as_mut(), available(vec![item(9)]));
        let dismiss = UiAction::Notifications(NotificationRequest::Dismiss(9));
        let clear = UiAction::Notifications(NotificationRequest::Clear);
        assert_eq!(
            action(&drawn, CLOSE, PointerButton::Left),
            Some(dismiss.clone()),
            "{engine}"
        );
        assert_eq!(
            action(&drawn, "CLEAR", PointerButton::Left),
            Some(clear),
            "{engine}"
        );
        let click = first_entry(&drawn).on_click().unwrap();
        assert_eq!(click.get(PointerButton::Right), Some(&dismiss), "{engine}");
        assert_eq!(click.get(PointerButton::Left), None, "{engine}");
    }
}

#[test]
fn test_a_left_click_on_a_row_runs_its_default_action_when_it_has_one() {
    let action = |key: &str| NotificationAction::new(key.into(), "Open".into());
    let offering = item(9).with_actions(vec![action("reply"), action("default")]);
    let dismiss = UiAction::Notifications(NotificationRequest::Dismiss(9));
    let invocation = Invocation::new(9, "default".into());
    let invoke = UiAction::Notifications(NotificationRequest::Invoke(invocation));
    for engine in ENGINES {
        let mut list = module(engine, &[]);
        let drawn = show(list.as_mut(), available(vec![offering.clone()]));
        let click = first_entry(&drawn).on_click().unwrap();
        assert_eq!(click.get(PointerButton::Left), Some(&invoke), "{engine}");
        assert_eq!(click.get(PointerButton::Right), Some(&dismiss), "{engine}");
        let chip = self::action(&drawn, CLOSE, PointerButton::Left);
        assert_eq!(chip.as_ref(), Some(&dismiss), "{engine}");
    }
}

#[test]
fn test_a_row_with_no_default_action_has_no_left_click() {
    let reply = NotificationAction::new("reply".into(), "Reply".into());
    for engine in ENGINES {
        let mut list = module(engine, &[]);
        let offering = item(9).with_actions(vec![reply.clone()]);
        let drawn = show(list.as_mut(), available(vec![offering]));
        let click = first_entry(&drawn).on_click().unwrap();
        assert_eq!(click.get(PointerButton::Left), None, "{engine}");
    }
}

#[test]
fn test_the_time_format_option_says_how_each_time_is_written() {
    for engine in ENGINES {
        let option = DynamicValue::String("age".into());
        let mut list = module(engine, &[("time_format", option)]);
        let drawn = show(list.as_mut(), available(vec![item(1)]));
        assert!(texts(&drawn).contains(&"2m".to_string()), "{engine}");
    }
}

#[test]
fn test_what_shows_on_a_surface_counts_as_read_once_the_surface_shows() {
    for engine in ENGINES {
        let mut list = module(engine, &[]);
        let unread = || available(vec![item(1)]).with_unread(1);
        refresh(list.as_mut(), unread(), Visibility::Hidden);
        assert_eq!(list.take_notification_requests(), [], "{engine}");
        refresh(list.as_mut(), unread(), Visibility::Shown);
        assert_eq!(
            list.take_notification_requests(),
            [NotificationRequest::MarkRead],
            "{engine}"
        );
    }
}

#[test]
fn test_the_list_in_the_popup_leaves_reading_to_the_indicator() {
    for engine in ENGINES {
        let host = DynamicValue::String("popup".into());
        let mut list = module(engine, &[("host", host)]);
        let unread = available(vec![item(1)]).with_unread(1);
        refresh(list.as_mut(), unread, Visibility::Shown);
        assert_eq!(list.take_notification_requests(), [], "{engine}");
    }
}

/// The images of the only row, of an item with the pictures given.
fn images_of(engine: &str, (image, icon): (&str, &str)) -> Vec<(String, String)> {
    let item = item(9);
    let item = if image.is_empty() {
        item
    } else {
        item.with_image(image.into())
    };
    let item = if icon.is_empty() {
        item
    } else {
        item.with_icon(icon.into())
    };
    let mut list = module(engine, &[]);
    let drawn = show(list.as_mut(), available(vec![item]));
    let mut images = Vec::new();
    collect_images(&drawn, &mut images);
    images
}

/// The image takes the large place and the icon the band; either alone takes the large place.
#[test]
fn test_the_content_picture_is_large_and_the_icon_goes_to_the_band_or_takes_its_place() {
    let drawn = |class: &str, src: &str| (class.to_owned(), src.to_owned());
    for engine in ENGINES {
        assert_eq!(
            images_of(engine, ("notification:a", "notification:b")),
            [
                drawn("app-icon", "notification:b"),
                drawn("picture", "notification:a")
            ],
            "{engine}"
        );
        assert_eq!(
            images_of(engine, ("", "notification:b")),
            [drawn("picture", "notification:b")],
            "{engine}"
        );
        assert_eq!(
            images_of(engine, ("notification:a", "")),
            [drawn("picture", "notification:a")],
            "{engine}"
        );
        assert_eq!(images_of(engine, ("", "")), [], "{engine}");
    }
}
