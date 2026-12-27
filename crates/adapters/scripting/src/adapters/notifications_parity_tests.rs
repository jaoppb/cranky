//! `signals.notifications` and `signals.time.unix`, read from a Lua and from a Rhai script.
use crate::adapters::{LuaEngineAdapter, RhaiEngineAdapter};
use crate::ports::ScriptEnginePort;
use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::notifications::{
    DoNotDisturb, NotificationAction, NotificationItem, NotificationsState, Service, Toast, Urgency,
};
use cranky_module_runtime::ports::{AnyModulePort, BarView, InitContext};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{ModuleName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::VNodeKind;
use cranky_time::LocalTime;

/// A script of each engine that shows every key it reads of the state and of its two items.
const LUA_NOTIFICATIONS: &str = r#"
    function metadata() return { subscriptions = { "notifications" }, styles = {} } end
    function refresh() end
    function render(monitor)
        local state = signals.notifications
        local out = { tostring(state.available), tostring(state.dnd), tostring(state.unread),
            tostring(state.urgent),
            tostring(#state.items) }
        for _, item in ipairs(state.items) do
            for _, key in ipairs({ "id", "app", "summary", "body", "urgency", "time", "toast",
                    "count" }) do
                table.insert(out, tostring(item[key]))
            end
            table.insert(out, item.value == nil and "none" or tostring(item.value))
            for _, action in ipairs(item.actions) do
                table.insert(out, action.key .. "=" .. action.label)
            end
        end
        return ui.text({ text = table.concat(out, " ") })
    end
"#;
const RHAI_NOTIFICATIONS: &str = r#"
    fn metadata() { #{ subscriptions: ["notifications"], styles: [] } }
    fn refresh() {}
    fn render(monitor) {
        let state = signals.notifications;
        let out = state.available.to_string() + " " + state.dnd.to_string() + " "
            + state.unread.to_string() + " "
            + state.urgent.to_string() + " " + state.items.len().to_string();
        for item in state.items {
            for key in ["id", "app", "summary", "body", "urgency", "time", "toast", "count"] {
                out += " " + item[key].to_string();
            }
            out += " " + if item.value == () { "none" } else { item.value.to_string() };
            for action in item.actions {
                out += " " + action.key + "=" + action.label;
            }
        }
        ui.text(#{ text: out })
    }
"#;

const LUA_UNIX: &str = r#"
    function metadata() return { subscriptions = { "time" }, styles = {} } end
    function refresh() end
    function render(monitor) return ui.text({ text = tostring(signals.time.unix) }) end
"#;
const RHAI_UNIX: &str = r#"
    fn metadata() { #{ subscriptions: ["time"], styles: [] } }
    fn refresh() {}
    fn render(monitor) { ui.text(#{ text: signals.time.unix.to_string() }) }
"#;

/// The module `engine` loads from `source`, initialized.
fn module(engine: &dyn ScriptEnginePort, source: &str) -> Box<dyn AnyModulePort> {
    let mut module = engine.load_module("notifications", source).unwrap();
    let config = ModuleConfig::new(ModuleName::new("notifications"), ModuleOptions::default());
    let full = Config::default();
    module
        .init(&config, &InitContext::new(&full, &BarView::default()))
        .unwrap();
    module
}

/// What the module shows after `changed` changed on `hub`.
fn shown(
    (engine, source): (&dyn ScriptEnginePort, &str),
    hub: &SignalHub,
    changed: SignalKind,
) -> String {
    let mut module = module(engine, source);
    module.refresh(hub, &[changed]);
    match module.render_on(&MonitorId::new("DP-1")).kind() {
        VNodeKind::Text { text } => text.as_str().to_string(),
        other => panic!("a text: {other:?}"),
    }
}

/// A hub listing one item with every key set and one with no progress or action.
fn hub_with_two_items() -> SignalHub {
    let text = |app: &str| (app.to_string(), "Hi".to_string(), "There".to_string());
    let full = NotificationItem::new(7, text("mail"), 1_795_000_000)
        .with_urgency(Urgency::Critical)
        .with_toast(Toast::Shown)
        .with_actions(vec![
            NotificationAction::new("default".into(), "Open".into()),
            NotificationAction::new("reply".into(), "Reply".into()),
        ])
        .with_value(40)
        .with_count(3);
    let bare = NotificationItem::new(6, text("chat"), 1_794_999_000).with_urgency(Urgency::Low);
    let state = NotificationsState::new(Service::Available, vec![full, bare])
        .with_dnd(DoNotDisturb::Active)
        .with_unread(2)
        .with_urgent(1);
    let hub = SignalHub::new(Config::default());
    hub.notifications_tx().send(state).unwrap();
    hub
}

#[test]
fn test_both_engines_read_every_key_of_the_notifications_signal() {
    let expected = "true true 2 1 2 \
        7 mail Hi There critical 1795000000 true 3 40 default=Open reply=Reply \
        6 chat Hi There low 1794999000 false 1 none";
    let hub = hub_with_two_items();
    let engines: [(&dyn ScriptEnginePort, &str); 2] = [
        (&LuaEngineAdapter::default(), LUA_NOTIFICATIONS),
        (&RhaiEngineAdapter::default(), RHAI_NOTIFICATIONS),
    ];
    for engine in engines {
        assert_eq!(shown(engine, &hub, SignalKind::Notifications), expected);
    }
}

#[test]
fn test_notifications_in_metadata_subscribes_both_engines_to_the_signal() {
    let engines: [(&dyn ScriptEnginePort, &str); 2] = [
        (&LuaEngineAdapter::default(), LUA_NOTIFICATIONS),
        (&RhaiEngineAdapter::default(), RHAI_NOTIFICATIONS),
    ];
    for (engine, source) in engines {
        let module = module(engine, source);
        assert_eq!(module.subscriptions(), [SignalKind::Notifications]);
    }
}

#[test]
fn test_both_engines_read_the_epoch_seconds_of_the_published_time() {
    let hub = SignalHub::new(Config::default());
    hub.time_tx().send(LocalTime::utc(1_795_000_000)).unwrap();
    let engines: [(&dyn ScriptEnginePort, &str); 2] = [
        (&LuaEngineAdapter::default(), LUA_UNIX),
        (&RhaiEngineAdapter::default(), RHAI_UNIX),
    ];
    for engine in engines {
        assert_eq!(shown(engine, &hub, SignalKind::Time), "1795000000");
    }
}
