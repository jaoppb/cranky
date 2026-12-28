//! Tests of the built-in `notification_toasts` module, each one run against both the Lua and the
//! Rhai script.

use super::tests::{collect_images, collect_texts, get_test_env, init_builtin, render_on};
use cranky_config::domain::{Config, Visibility};
use cranky_events::core::PointerButton;
use cranky_events::signals::{BarSite, BarState, BarStatesMap, SignalHub, SignalKind};
use cranky_events::state::notifications::{
    DoNotDisturb, Invocation, NotificationAction, NotificationItem, NotificationRequest,
    NotificationsState, Service, Toast, Urgency,
};
use cranky_events::state::workspaces::{Monitor, MonitorName, WorkspaceId};
use cranky_module_runtime::ports::AnyModulePort;
use cranky_primitives::{BarName, DynamicValue, ModuleOptions, MonitorId, Scale};
use cranky_render::vdom::adapters::differ::DefaultVdomDiffAdapter;
use cranky_render::vdom::domain::{BarCommand, BarMonitors, BarVerb, UiAction, VNode};
use cranky_render::vdom::ports::VdomDiffPort;
use cranky_test_utils::capture_logs;
use std::collections::{BTreeMap, HashMap};

const ENGINES: [&str; 2] = ["lua", "rhai"];
/// The surface a module built without a bar view says it sits on.
const SURFACE: &str = "main";

fn module(engine: &str, options: &[(&str, DynamicValue)]) -> Box<dyn AnyModulePort> {
    let options: HashMap<String, DynamicValue> = options
        .iter()
        .map(|(key, value)| ((*key).to_string(), value.clone()))
        .collect();
    let env = get_test_env();
    init_builtin(
        &env,
        ("notification_toasts", engine),
        ModuleOptions::new(options),
    )
}

/// A toast `id` saying `summary`, of `urgency`.
fn item(id: u32, summary: &str, urgency: Urgency) -> NotificationItem {
    let text = ("mail".to_string(), summary.to_string(), String::new());
    NotificationItem::new(id, text, 3_600)
        .with_urgency(urgency)
        .with_toast(Toast::Shown)
}

fn normal(id: u32) -> NotificationItem {
    item(id, &format!("n{id}"), Urgency::Normal)
}

/// What a refresh of `module` is given: the list, whether the surface shows on `DP-1`, and the
/// focused output.
struct Given {
    state: NotificationsState,
    visibility: Visibility,
    focused: Option<&'static str>,
}

impl Given {
    fn items(items: Vec<NotificationItem>) -> Self {
        Self {
            state: NotificationsState::new(Service::Available, items),
            visibility: Visibility::Hidden,
            focused: None,
        }
    }

    fn visible(mut self) -> Self {
        self.visibility = Visibility::Shown;
        self
    }

    fn focused(mut self, output: &'static str) -> Self {
        self.focused = Some(output);
        self
    }

    /// Refreshes `module` with this and returns the surface commands it queued.
    fn refresh(self, module: &mut dyn AnyModulePort) -> Vec<BarCommand> {
        let hub = SignalHub::new(Config::default());
        hub.notifications_tx().send_replace(self.state);
        let site = BarSite::new(BarName::new(SURFACE).unwrap(), MonitorId::new("DP-1"));
        let states: BarStatesMap =
            std::iter::once((site, BarState::new(self.visibility))).collect();
        hub.bars_tx().send_replace(states);
        let scales = ["DP-1", "DP-2"].map(|name| (MonitorId::new(name), Scale::new(1.0)));
        hub.monitor_scales_tx().send_replace(HashMap::from(scales));
        hub.hyprland_tx().send_replace(hyprland(self.focused));
        hub.time_tx().send_replace(cranky_time::LocalTime::utc(0));
        module.refresh(
            &hub,
            &[
                SignalKind::Notifications,
                SignalKind::Bars,
                SignalKind::Hyprland,
                SignalKind::Time,
            ],
        );
        module.take_bar_commands()
    }
}

fn hyprland(focused: Option<&str>) -> cranky_events::signals::HyprlandState {
    let monitors: BTreeMap<_, _> = ["DP-1", "DP-2"]
        .map(|name| {
            let name = MonitorName::new(name);
            let monitor = Monitor::new(name.clone(), WorkspaceId::new(1), None);
            (name, monitor)
        })
        .into();
    cranky_events::signals::HyprlandState::new(
        BTreeMap::new(),
        monitors,
        focused.map(MonitorName::new),
    )
}

fn command(verb: BarVerb, monitors: Option<BarMonitors>) -> BarCommand {
    BarCommand::new(verb, SURFACE.into(), monitors)
}

fn show() -> BarCommand {
    command(BarVerb::Show, Some(BarMonitors::Focused))
}

fn hide() -> BarCommand {
    command(BarVerb::Hide, Some(BarMonitors::All))
}

fn texts(tree: &VNode) -> Vec<String> {
    let mut texts = Vec::new();
    collect_texts(tree, &mut texts);
    texts
}

fn tree(module: &dyn AnyModulePort) -> VNode {
    render_on(module, "DP-1")
}

/// The summaries drawn, in order: the texts that start with `n` or `c` and a number.
fn summaries(module: &dyn AnyModulePort) -> Vec<String> {
    texts(&tree(module))
        .into_iter()
        .filter(|text| {
            text.get(1..)
                .is_some_and(|rest| rest.parse::<u32>().is_ok())
                && (text.starts_with('n') || text.starts_with('c'))
        })
        .collect()
}

fn classes(node: &VNode) -> String {
    format!("{:?}", node.class_names())
}

#[test]
fn test_the_stack_holds_five_and_says_how_many_wait() {
    for engine in ENGINES {
        let mut toasts = module(engine, &[]);
        Given::items((1..=7).rev().map(normal).collect()).refresh(toasts.as_mut());
        assert_eq!(
            summaries(toasts.as_ref()),
            ["n7", "n6", "n5", "n4", "n3"],
            "{engine}"
        );
        assert!(
            texts(&tree(toasts.as_ref())).contains(&"+2 more".to_string()),
            "{engine}"
        );
    }
}

#[test]
fn test_a_redraw_over_the_limit_logs_no_warning() {
    for engine in ENGINES {
        let mut toasts = module(engine, &[]);
        Given::items((1..=7).map(normal).collect()).refresh(toasts.as_mut());
        let (old, new) = (tree(toasts.as_ref()), tree(toasts.as_ref()));
        let logs = capture_logs(|| {
            DefaultVdomDiffAdapter::new().diff(Some(&old), &new);
        });
        assert!(!logs.contains("WARN"), "{engine}: {logs}");
    }
}

#[test]
fn test_a_critical_one_stays_visible_in_a_burst_of_normal_ones() {
    for engine in ENGINES {
        let mut toasts = module(engine, &[]);
        let mut items: Vec<_> = (2..=10).rev().map(normal).collect();
        items.push(item(1, "c1", Urgency::Critical));
        Given::items(items).refresh(toasts.as_mut());
        let shown = summaries(toasts.as_ref());
        assert_eq!(shown.first().map(String::as_str), Some("c1"), "{engine}");
        assert_eq!(shown.len(), 5, "{engine}");
    }
}

#[test]
fn test_the_limit_option_bounds_the_stack_and_a_bad_one_keeps_five() {
    for engine in ENGINES {
        for (limit, expected) in [
            (DynamicValue::Number(2.0), 2),
            (DynamicValue::Number(0.0), 5),
            (DynamicValue::String("2".into()), 5),
        ] {
            let mut toasts = module(engine, &[("limit", limit)]);
            Given::items((1..=7).map(normal).collect()).refresh(toasts.as_mut());
            assert_eq!(summaries(toasts.as_ref()).len(), expected, "{engine}");
        }
    }
}

#[test]
fn test_do_not_disturb_shows_only_critical_toasts() {
    for engine in ENGINES {
        let mut toasts = module(engine, &[]);
        let mut given = Given::items(vec![normal(2), item(1, "c1", Urgency::Critical)]);
        given.state = given.state.with_dnd(DoNotDisturb::Active);
        given.refresh(toasts.as_mut());
        assert_eq!(summaries(toasts.as_ref()), ["c1"], "{engine}");
    }
}

#[test]
fn test_an_entry_that_is_no_toast_is_not_drawn() {
    for engine in ENGINES {
        let mut toasts = module(engine, &[]);
        let listed = normal(1).with_toast(Toast::Hidden);
        let commands = Given::items(vec![listed]).refresh(toasts.as_mut());
        assert_eq!(commands, [], "{engine}");
        assert!(tree(toasts.as_ref()).children().is_empty(), "{engine}");
    }
}

/// A toast that arrived at 14:03 UTC with a long body, a progress of 40 and three arrivals.
fn full_item() -> NotificationItem {
    let text = (
        "backup".into(),
        "n1".into(),
        "a long body\nsecond line".into(),
    );
    NotificationItem::new(1, text, 3_600 * 14 + 180)
        .with_toast(Toast::Shown)
        .with_value(40)
        .with_count(3)
}

#[test]
fn test_a_card_says_the_app_count_time_and_text_and_draws_the_progress() {
    for engine in ENGINES {
        let mut toasts = module(engine, &[]);
        Given::items(vec![full_item()]).refresh(toasts.as_mut());
        let drawn = tree(toasts.as_ref());
        assert_eq!(
            texts(&drawn),
            ["BACKUP", "x3", "14:03", "n1", "a long body\nsecond line"],
            "{engine}"
        );
        assert!(format!("{drawn:?}").contains("Progress"), "{engine}");
    }
}

#[test]
fn test_the_time_format_option_says_how_a_toast_writes_its_time() {
    for engine in ENGINES {
        let option = DynamicValue::String("at %H%M".into());
        let mut toasts = module(engine, &[("time_format", option)]);
        Given::items(vec![normal(1)]).refresh(toasts.as_mut());
        let drawn = texts(&tree(toasts.as_ref()));
        assert!(
            drawn.contains(&"at 0100".to_string()),
            "{engine}: {drawn:?}"
        );
    }
}

#[test]
fn test_each_urgency_is_a_class_and_a_critical_one_also_says_so() {
    for engine in ENGINES {
        for (urgency, class, title) in [
            (Urgency::Low, "low", "MAIL"),
            (Urgency::Normal, "normal", "MAIL"),
            (Urgency::Critical, "critical", "! URGENT · MAIL"),
        ] {
            let mut toasts = module(engine, &[]);
            Given::items(vec![item(1, "n1", urgency)]).refresh(toasts.as_mut());
            let drawn = tree(toasts.as_ref());
            let card = drawn.children().first().unwrap();
            assert!(classes(card).contains(class), "{engine}: {}", classes(card));
            assert_eq!(
                texts(card).first().map(String::as_str),
                Some(title),
                "{engine}"
            );
        }
    }
}

/// The left and right click of the only toast, of `item`.
fn clicks(engine: &str, item: NotificationItem) -> [Option<UiAction>; 2] {
    let mut toasts = module(engine, &[]);
    Given::items(vec![item]).refresh(toasts.as_mut());
    let drawn = tree(toasts.as_ref());
    let click = drawn.children()[0].on_click().unwrap();
    [PointerButton::Left, PointerButton::Right].map(|button| click.get(button).cloned())
}

/// Toast 9, offering an action for each of `keys`.
fn offering(keys: &[&str]) -> NotificationItem {
    let action = |key: &&str| NotificationAction::new((*key).into(), "Open".into());
    normal(9).with_actions(keys.iter().map(action).collect())
}

#[test]
fn test_a_left_click_runs_the_default_action_and_a_right_click_still_dismisses() {
    let dismiss = UiAction::Notifications(NotificationRequest::Dismiss(9));
    let invocation = Invocation::new(9, "default".into());
    let invoke = UiAction::Notifications(NotificationRequest::Invoke(invocation));
    for engine in ENGINES {
        let both = clicks(engine, offering(&["reply", "default"]));
        assert_eq!(
            both,
            [Some(invoke.clone()), Some(dismiss.clone())],
            "{engine}"
        );
        let without = clicks(engine, offering(&["reply"]));
        assert_eq!(
            without,
            [Some(dismiss.clone()), Some(dismiss.clone())],
            "{engine}"
        );
    }
}

#[test]
fn test_both_clicks_dismiss_a_toast_without_actions() {
    for engine in ENGINES {
        let mut toasts = module(engine, &[]);
        Given::items(vec![normal(9)]).refresh(toasts.as_mut());
        let drawn = tree(toasts.as_ref());
        let click = drawn.children().first().unwrap().on_click().unwrap();
        let dismiss = UiAction::Notifications(NotificationRequest::Dismiss(9));
        for button in [PointerButton::Left, PointerButton::Right] {
            assert_eq!(click.get(button), Some(&dismiss), "{engine}");
        }
    }
}

#[test]
fn test_the_surface_shows_with_the_first_toast_and_hides_with_the_last() {
    for engine in ENGINES {
        let mut toasts = module(engine, &[]);
        let module = toasts.as_mut();
        assert_eq!(Given::items(vec![]).refresh(module), [], "{engine}");
        assert_eq!(
            Given::items(vec![normal(1)]).refresh(module),
            [show()],
            "{engine}"
        );
        let again = Given::items(vec![normal(1)]).visible().refresh(module);
        assert_eq!(again, [], "{engine}");
        let gone = Given::items(vec![]).visible().refresh(module);
        assert_eq!(gone, [hide()], "{engine}");
    }
}

/// The signal that says the surface shows may lag behind the request to show it.
#[test]
fn test_a_toast_closed_at_once_still_hides_and_the_next_one_shows() {
    for engine in ENGINES {
        let mut toasts = module(engine, &[]);
        let module = toasts.as_mut();
        Given::items(vec![normal(1)]).refresh(module);
        assert_eq!(Given::items(vec![]).refresh(module), [hide()], "{engine}");
        assert_eq!(
            Given::items(vec![normal(2)]).refresh(module),
            [show()],
            "{engine}"
        );
    }
}

#[test]
fn test_a_surface_hidden_by_hand_stays_hidden_until_the_next_arrival() {
    for engine in ENGINES {
        let mut toasts = module(engine, &[]);
        let module = toasts.as_mut();
        Given::items(vec![normal(2), normal(1)]).refresh(module);
        let dismissed = Given::items(vec![normal(1)]).refresh(module);
        assert_eq!(dismissed, [], "{engine}");
        let arrived = Given::items(vec![normal(3), normal(1)]).refresh(module);
        assert_eq!(arrived, [show()], "{engine}");
    }
}

#[test]
fn test_follow_says_when_the_stack_moves_to_the_focused_output() {
    let moved = [hide(), show()];
    for engine in ENGINES {
        for (follow, on_focus, on_arrival) in [
            ("arrival", &[][..], &moved[..]),
            ("stay", &[][..], &[][..]),
            ("focus", &moved[..], &[][..]),
        ] {
            let option = DynamicValue::String(follow.into());
            let mut toasts = module(engine, &[("follow", option)]);
            let module = toasts.as_mut();
            Given::items(vec![normal(1)])
                .focused("DP-1")
                .refresh(module);
            let focus = Given::items(vec![normal(1)]).visible().focused("DP-2");
            assert_eq!(focus.refresh(module), on_focus, "{engine} {follow}");
            let next = Given::items(vec![normal(2), normal(1)])
                .visible()
                .focused("DP-2");
            assert_eq!(next.refresh(module), on_arrival, "{engine} {follow}");
        }
    }
}

/// The images of the only toast, of an item with the pictures given.
fn images_of(engine: &str, (image, icon): (&str, &str)) -> Vec<(String, String)> {
    let item = normal(9);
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
    let mut toasts = module(engine, &[]);
    Given::items(vec![item]).refresh(toasts.as_mut());
    let drawn = tree(toasts.as_ref());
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
