//! `ui.action.notifications` builds the same action, and `sys.notifications` queues the same
//! requests, from a Lua and from a Rhai script, and both fail on the same calls.
use crate::adapters::lua::tests::support::{eval_node as lua_node, eval_node_error};
use crate::adapters::rhai::tests::support::render_body as rhai_node;
use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::core::PointerButton;
use cranky_events::state::notifications::{DoNotDisturb, Invocation, NotificationRequest};
use cranky_module_runtime::ports::{AnyModulePort, BarView, RenderContext};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{FunctionName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::{UiAction, VNode};

/// A Lua and a Rhai module made of the `lua` and the `rhai` source.
fn modules(lua: &str, rhai: &str) -> [Box<dyn AnyModulePort>; 2] {
    let lua_module = crate::adapters::lua::LuaModule::new("notes".into(), lua.to_string());
    let rhai_module = crate::adapters::rhai::RhaiModule::new("notes".into(), rhai).unwrap();
    let mut modules: [Box<dyn AnyModulePort>; 2] = [Box::new(lua_module), Box::new(rhai_module)];
    let config = ModuleConfig::new("notes".into(), ModuleOptions::default());
    for module in &mut modules {
        module
            .init_in_main_bar(&config, &Config::default())
            .unwrap();
    }
    modules
}

/// A Lua and a Rhai module whose `queue` function runs the `lua` and the `rhai` body.
fn queueing(lua: &str, rhai: &str) -> [Box<dyn AnyModulePort>; 2] {
    modules(
        &format!("function queue() {lua} end function render(monitor) end"),
        &format!("fn queue(ctx) {{ {rhai} }} fn render(monitor) {{ }}"),
    )
}

/// The request to run the action `key` of the entry 7.
fn invoke(key: &str) -> NotificationRequest {
    NotificationRequest::Invoke(Invocation::new(7, key.into()))
}

/// The left-click action of `node`.
fn click_of(node: &VNode) -> Option<UiAction> {
    node.on_click()?.get(PointerButton::Left).cloned()
}

/// The Lua chunk and the Rhai body of a text whose `on_click` is `call`.
fn text_calling(call: &str) -> (String, String) {
    (
        format!(r#"return ui.text({{ text = "t", on_click = {call} }})"#),
        format!(r#"ui.text(#{{ text: "t", on_click: {call} }})"#),
    )
}

#[test]
fn test_both_engines_build_the_same_click_actions() {
    let cases = [
        (r#""dismiss", 7"#, NotificationRequest::Dismiss(7)),
        (r#""dismiss", 7.0"#, NotificationRequest::Dismiss(7)),
        (r#""clear""#, NotificationRequest::Clear),
        (r#""toggle_dnd""#, NotificationRequest::ToggleDnd),
        (r#""mark_read""#, NotificationRequest::MarkRead),
        (r#""invoke", 7"#, invoke("default")),
        (r#""invoke", 7, "reply""#, invoke("reply")),
    ];
    for (arguments, request) in cases {
        let call = format!("ui.action.notifications({arguments})");
        let (lua, rhai) = text_calling(&call);
        let expected = Some(UiAction::Notifications(request));
        assert_eq!(click_of(&lua_node(&lua)), expected, "{call}");
        assert_eq!(click_of(&rhai_node(&rhai)), expected, "{call}");
    }
}

/// What `ui.action.notifications` rejects, as its arguments.
const BAD_ACTIONS: [&str; 17] = [
    r#""dismiss""#,
    r#""dismiss", -1"#,
    r#""dismiss", 7.5"#,
    r#""dismiss", "7""#,
    r#""clear", 7"#,
    r#""toggle_dnd", true"#,
    r#""mark_read", 7"#,
    r#""set_dnd", true"#,
    r#""open""#,
    r#""dismiss", 7, 8"#,
    r#""invoke""#,
    r#""invoke", -1"#,
    r#""invoke", 7.5, "reply""#,
    r#""invoke", "7""#,
    r#""invoke", 7, 8"#,
    r#""invoke", 7, true"#,
    r#""invoke", 7, "reply", 8"#,
];

#[test]
fn test_a_bad_click_action_is_a_script_error_in_both_engines() {
    for arguments in BAD_ACTIONS {
        let call = format!("ui.action.notifications({arguments})");
        let (lua, rhai) = text_calling(&call);
        let _ = eval_node_error(&lua);
        let source = format!("fn render(monitor) {{ {rhai} }}");
        let module = crate::adapters::rhai::RhaiModule::new("notes".into(), &source).unwrap();
        let (monitor, bar) = (MonitorId::new("DP-1"), BarView::default());
        let context = RenderContext::new(&monitor, &bar);
        assert!(module.try_render(&context).is_err(), "{call}");
    }
}

#[test]
fn test_both_engines_queue_the_same_requests() {
    let calls = [
        "sys.notifications.dismiss(7)",
        "sys.notifications.clear()",
        "sys.notifications.set_dnd(true)",
        "sys.notifications.set_dnd(false)",
        "sys.notifications.toggle_dnd()",
        "sys.notifications.mark_read()",
    ];
    let (lua, rhai) = (calls.join(" "), calls.join("; "));
    let expected = [
        NotificationRequest::Dismiss(7),
        NotificationRequest::Clear,
        NotificationRequest::SetDnd(DoNotDisturb::Active),
        NotificationRequest::SetDnd(DoNotDisturb::Inactive),
        NotificationRequest::ToggleDnd,
        NotificationRequest::MarkRead,
    ];
    for mut module in queueing(&lua, &rhai) {
        module.call_function(&FunctionName::new("queue")).unwrap();
        assert_eq!(module.take_notification_requests(), expected);
        assert_eq!(module.take_notification_requests(), []);
    }
}

/// What `sys.notifications` rejects.
const BAD_CALLS: [&str; 20] = [
    "sys.notifications.dismiss()",
    "sys.notifications.dismiss(-1)",
    "sys.notifications.dismiss(4294967296)",
    r#"sys.notifications.dismiss("7")"#,
    "sys.notifications.dismiss(7, 8)",
    "sys.notifications.clear(7)",
    "sys.notifications.set_dnd()",
    "sys.notifications.set_dnd(1)",
    "sys.notifications.toggle_dnd(true)",
    "sys.notifications.mark_read(7)",
    "sys.notifications.open()",
    "sys.notifications.invoke()",
    "sys.notifications.invoke(-1)",
    r#"sys.notifications.invoke("7")"#,
    "sys.notifications.invoke(7, 8)",
    "sys.notifications.invoke(7, true)",
    r#"sys.notifications.invoke(7, "reply", 8)"#,
    "sys.notifications.set_dnd(true, 8)",
    "sys.notifications.toggle_dnd(1, 8)",
    "sys.notifications.mark_read(1, 8)",
];

#[test]
fn test_a_bad_call_is_a_script_error_in_both_engines_and_queues_nothing() {
    for call in BAD_CALLS {
        for mut module in queueing(call, call) {
            let result = module.call_function(&FunctionName::new("queue"));
            assert!(result.is_err(), "{call}");
            assert_eq!(module.take_notification_requests(), [], "{call}");
        }
    }
}

#[test]
fn test_both_engines_queue_an_invoke_with_and_without_a_key() {
    let mut modules = modules(
        "function queue() sys.notifications.invoke(7) sys.notifications.invoke(7, nil) \
         sys.notifications.invoke(7, 'reply') end function render(monitor) end",
        "fn queue(ctx) { sys.notifications.invoke(7); sys.notifications.invoke(7, ()); \
         sys.notifications.invoke(7, \"reply\") } fn render(monitor) { }",
    );
    for module in &mut modules {
        module.call_function(&FunctionName::new("queue")).unwrap();
        assert_eq!(
            module.take_notification_requests(),
            [invoke("default"), invoke("default"), invoke("reply")]
        );
    }
}

#[test]
fn test_a_nil_id_counts_as_no_id() {
    let mut modules = modules(
        "function queue() sys.notifications.clear(nil) end function render(monitor) end",
        "fn queue(ctx) { sys.notifications.clear(()) } fn render(monitor) { }",
    );
    for module in &mut modules {
        module.call_function(&FunctionName::new("queue")).unwrap();
        assert_eq!(
            module.take_notification_requests(),
            [NotificationRequest::Clear]
        );
    }
}

#[test]
fn test_clear_still_empties_a_map_of_a_rhai_script() {
    let mut module = crate::adapters::rhai::RhaiModule::new(
        "notes".into(),
        "fn queue(ctx) { let map = #{ a: 1 }; map.clear(); \
         if map.len() == 0 { sys.notifications.mark_read() } } fn render(monitor) { }",
    )
    .unwrap();
    module.call_function(&FunctionName::new("queue")).unwrap();
    assert_eq!(
        module.take_notification_requests(),
        [NotificationRequest::MarkRead]
    );
}
