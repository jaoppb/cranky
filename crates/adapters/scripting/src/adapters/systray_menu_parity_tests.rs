//! `ui.action.systray_menu`, `sys.systray.close_menu` and `signals.systray_menu` behave the same
//! from a Lua and from a Rhai script.
use crate::adapters::lua::tests::support::{eval_node as lua_node, eval_node_error};
use crate::adapters::rhai::tests::support::render_body as rhai_node;
use crate::adapters::{LuaEngineAdapter, RhaiEngineAdapter};
use crate::ports::ScriptEnginePort;
use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::core::PointerButton;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::systray::{
    CheckState, IconImage, MenuEntry, MenuEntryId, MenuRequest, SystrayId, SystrayMenu, Toggle,
};
use cranky_module_runtime::ports::{AnyModulePort, BarView, InitContext, RenderContext};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::geometry::Size;
use cranky_primitives::{FunctionName, ModuleName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::{UiAction, VNodeKind};

/// The module `engine` loads from `source`, initialized.
fn module(engine: &dyn ScriptEnginePort, source: &str) -> Box<dyn AnyModulePort> {
    let mut module = engine.load_module("menus", source).unwrap();
    let config = ModuleConfig::new(ModuleName::new("menus"), ModuleOptions::default());
    let full = Config::default();
    module
        .init(&config, &InitContext::new(&full, &BarView::default()))
        .unwrap();
    module
}

/// A Lua and a Rhai module, each with its source.
fn modules(lua: &str, rhai: &str) -> [Box<dyn AnyModulePort>; 2] {
    [
        module(&LuaEngineAdapter::default(), lua),
        module(&RhaiEngineAdapter::default(), rhai),
    ]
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
    let seven = MenuEntryId::new(7);
    let cases = [
        (r#""activate", 7"#, MenuRequest::Activate(seven)),
        (r#""open", 7"#, MenuRequest::Open(seven)),
        (r#""close""#, MenuRequest::Close),
    ];
    for (arguments, request) in cases {
        let call = format!("ui.action.systray_menu({arguments})");
        let (lua, rhai) = text_calling(&call);
        let expected = Some(UiAction::SystrayMenu(request));
        for node in [lua_node(&lua), rhai_node(&rhai)] {
            let click = node.on_click().unwrap().get(PointerButton::Left);
            assert_eq!(click, expected.as_ref(), "{call}");
        }
    }
}

#[test]
fn test_an_unknown_verb_is_a_script_error_in_both_engines() {
    let (lua, rhai) = text_calling(r#"ui.action.systray_menu("toggle", 1)"#);
    let _ = eval_node_error(&lua);
    let source = format!("fn render(monitor) {{ {rhai} }}");
    let module = crate::adapters::rhai::RhaiModule::new("menus".into(), &source).unwrap();
    let (monitor, bar) = (MonitorId::new("DP-1"), BarView::default());
    assert!(
        module
            .try_render(&RenderContext::new(&monitor, &bar))
            .is_err()
    );
}

#[test]
fn test_close_menu_queues_one_close_in_both_engines() {
    let modules = modules(
        "function close() sys.systray.close_menu() end function render(monitor) end",
        "fn close(ctx) { sys.systray.close_menu() } fn render(monitor) { }",
    );
    for mut module in modules {
        assert_eq!(module.take_menu_request(), None);
        module.call_function(&FunctionName::new("close")).unwrap();
        assert_eq!(module.take_menu_request(), Some(MenuRequest::Close));
        assert_eq!(module.take_menu_request(), None);
    }
}

const LUA_MENU: &str = r#"
    function metadata() return { subscriptions = { "systray_menu" }, styles = {} } end
    function refresh() end
    function render(monitor)
        local menu = signals.systray_menu
        if menu == nil then return ui.text({ text = "closed" }) end
        local out = { menu.item, menu.monitor, tostring(#menu.open), tostring(menu.open[1]) }
        for _, entry in ipairs(menu.entries) do
            for _, key in ipairs({ "id", "kind", "label", "enabled", "checked" }) do
                table.insert(out, tostring(entry[key]))
            end
            table.insert(out, entry.toggle or "none")
            table.insert(out, entry.icon and tostring(#entry.icon.data) or "none")
            table.insert(out, entry.children and tostring(#entry.children) or "none")
        end
        return ui.text({ text = table.concat(out, " ") })
    end
"#;

const RHAI_MENU: &str = r#"
    fn metadata() { #{ subscriptions: ["systray_menu"], styles: [] } }
    fn refresh() {}
    fn render(monitor) {
        let menu = signals.systray_menu;
        if menu == () { return ui.text(#{ text: "closed" }); }
        let out = menu.item + " " + menu.monitor + " " + menu.open.len().to_string() + " "
            + menu.open[0].to_string();
        for entry in menu.entries {
            for key in ["id", "kind", "label", "enabled", "checked"] {
                out += " " + entry[key].to_string();
            }
            out += " " + if entry.toggle == () { "none" } else { entry.toggle };
            out += " " + if entry.icon == () { "none" } else { entry.icon.data.len().to_string() };
            out += " " + if entry.children == () { "none" }
                else { entry.children.len().to_string() };
        }
        ui.text(#{ text: out })
    }
"#;

/// An open menu with a marked entry with an icon and an empty submenu.
fn open_menu() -> SystrayMenu {
    let icon = IconImage::new(vec![1, 2, 3, 4], Size::new(1, 1));
    let marked = MenuEntry::new(MenuEntryId::new(1), "Mute")
        .with_toggle(Some(Toggle::Check), CheckState::Checked)
        .with_icon(Some(icon));
    let parent = MenuEntry::new(MenuEntryId::new(2), "More").with_children(Some(Vec::new()));
    SystrayMenu::new(
        (SystrayId::new("app"), MonitorId::new("DP-1")),
        vec![marked, parent],
        vec![MenuEntryId::new(2)],
    )
}

/// What `module` shows once the menu signal of `hub` changed.
fn shown(module: &mut dyn AnyModulePort, hub: &SignalHub) -> String {
    module.refresh(hub, &[SignalKind::SystrayMenu]);
    match module.render_on(&MonitorId::new("DP-1")).kind() {
        VNodeKind::Text { text } => text.as_str().to_string(),
        other => panic!("a text: {other:?}"),
    }
}

#[test]
fn test_both_engines_read_the_same_open_menu_and_none_when_closed() {
    let hub = SignalHub::new(Config::default());
    for mut module in modules(LUA_MENU, RHAI_MENU) {
        let _ = hub.systray_menu_tx().send_replace(Some(open_menu()));
        assert_eq!(
            shown(module.as_mut(), &hub),
            "app DP-1 1 2 1 entry Mute true true check 4 none 2 entry More true false none none 0"
        );
        let _ = hub.systray_menu_tx().send_replace(None);
        assert_eq!(shown(module.as_mut(), &hub), "closed");
    }
}
