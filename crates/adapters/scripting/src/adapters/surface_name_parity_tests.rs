//! Each surface name of the script API, and the bar name it replaces, in a Lua and in a Rhai
//! script.
use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::signals::{BarSite, BarState, BarStatesMap, SignalHub, SignalKind};
use cranky_module_runtime::ports::{
    AnyModulePort, BarView, InitContext, OnScreenSize, RenderContext,
};
use cranky_primitives::geometry::Size;
use cranky_primitives::{BarName, Edge, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::{VNode, VNodeKind};

/// The same module in both engines, loaded but not initialised.
fn both(lua: &str, rhai: &str) -> [Box<dyn AnyModulePort>; 2] {
    let lua = crate::adapters::lua::LuaModule::new("seen".into(), lua.to_string());
    let rhai = crate::adapters::rhai::RhaiModule::new("seen".into(), rhai).unwrap();
    [Box::new(lua), Box::new(rhai)]
}

fn init(module: &mut Box<dyn AnyModulePort>, bar: &BarView) {
    let config = Config::default();
    let module_config = ModuleConfig::new("seen".into(), ModuleOptions::default());
    module
        .init(&module_config, &InitContext::new(&config, bar))
        .unwrap();
}

fn text_on(module: &dyn AnyModulePort, bar: &BarView) -> String {
    let monitor = MonitorId::new("DP-1");
    let node: VNode = module.render(&RenderContext::new(&monitor, bar));
    let VNodeKind::Text { text } = node.kind() else {
        panic!("a text: {node:?}")
    };
    text.as_str().to_string()
}

fn right_bar() -> BarView {
    BarView::new(BarName::main(), Edge::Right, 40)
}

/// Modules that render what `surface` says.
fn surface_readers() -> [Box<dyn AnyModulePort>; 2] {
    both(
        r#"function render(monitor)
             return ui.text({ text = surface.name .. " " .. surface.anchor .. " "
               .. surface.orientation .. " " .. tostring(surface.width) .. "x"
               .. tostring(surface.height) })
           end"#,
        r#"fn render(monitor) {
             let width = if surface.width == () { "nil" } else { surface.width.to_string() };
             let height = if surface.height == () { "nil" } else { surface.height.to_string() };
             ui.text(#{ text: surface.name + " " + surface.anchor + " " + surface.orientation
               + " " + width + "x" + height })
           }"#,
    )
}

#[test]
fn surface_describes_the_surface_and_its_size_once_known_in_both_engines() {
    let sized = right_bar().with_on_screen(OnScreenSize::Pixels(Size::new(40, 1080)));

    for mut module in surface_readers() {
        init(&mut module, &right_bar());

        assert_eq!(
            text_on(module.as_ref(), &right_bar()),
            "main right vertical nilxnil"
        );
        assert_eq!(
            text_on(module.as_ref(), &sized),
            "main right vertical 40x1080"
        );
        assert_eq!(
            text_on(module.as_ref(), &right_bar()),
            "main right vertical nilxnil"
        );
    }
}

/// Modules that subscribe to `surfaces` and render what both names of the table and of the list
/// say.
fn surface_followers() -> [Box<dyn AnyModulePort>; 2] {
    both(
        r#"local seen = ""
           function metadata() return { subscriptions = { "surfaces" } } end
           function refresh()
             seen = tostring(signals.surfaces.main["DP-1"].visible)
               .. tostring(signals.bars.main["DP-1"].visible)
               .. config.surfaces[1] .. config.bars[1]
           end
           function render(monitor) return ui.text({ text = seen }) end"#,
        r#"let seen = "";
           fn metadata() { #{ subscriptions: ["surfaces"] } }
           fn refresh() {
             seen = signals.surfaces.main["DP-1"].visible.to_string()
               + signals.bars.main["DP-1"].visible.to_string()
               + config.surfaces[0] + config.bars[0];
           }
           fn render(monitor) { ui.text(#{ text: seen }) }"#,
    )
}

/// A hub whose surface `main` is shown on `DP-1`.
fn hub_showing_main() -> SignalHub {
    let hub = SignalHub::new(Config::default());
    let site = BarSite::new(BarName::main(), MonitorId::new("DP-1"));
    let shown = BarState::new(cranky_config::domain::Visibility::Shown);
    hub.bars_tx()
        .send(BarStatesMap::from([(site, shown)]))
        .unwrap();
    hub
}

#[test]
fn surfaces_are_listed_and_followed_under_both_names_in_both_engines() {
    let hub = hub_showing_main();
    for mut module in surface_followers() {
        init(&mut module, &right_bar());
        assert_eq!(module.subscriptions(), [SignalKind::Bars]);
        module.try_refresh(&hub, &[SignalKind::Bars]).unwrap();

        assert_eq!(text_on(module.as_ref(), &right_bar()), "truetruemainmain");
    }
}

/// Modules that queue a command and build an action under `name`.
fn commanders(name: &str) -> [Box<dyn AnyModulePort>; 2] {
    let lua = format!(
        r#"function render(monitor)
             sys.{name}("hide", "drawer")
             local act = ui.action.{name}("toggle", "drawer")
             return ui.text({{ text = "x", on_click = {{ left = act }} }})
           end"#
    );
    let rhai = format!(
        r#"fn render(monitor) {{
             sys.{name}("hide", "drawer", #{{ monitor: "DP-1" }});
             let act = ui.action.{name}("toggle", "drawer");
             ui.text(#{{ text: "x", on_click: #{{ left: act }} }})
           }}"#
    );
    both(&lua, &rhai)
}

#[test]
fn sys_and_ui_action_take_surface_and_bar_alike_in_both_engines() {
    for name in ["surface", "bar"] {
        for mut module in commanders(name) {
            init(&mut module, &right_bar());
            let node = module.render(&RenderContext::new(&MonitorId::new("DP-1"), &right_bar()));

            assert_eq!(module.take_bar_commands().len(), 1, "{name}");
            let written = format!("{node:?}");
            assert!(written.contains("Toggle"), "{name}: {written}");
            assert!(written.contains("drawer"), "{name}: {written}");
        }
    }
}
