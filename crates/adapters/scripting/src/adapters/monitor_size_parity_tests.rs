//! `monitor.width` and `monitor.height` in a Lua and in a Rhai script.
use super::test_support::hub_with_monitors;
use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::signals::SignalHub;
use cranky_module_runtime::ports::{AnyModulePort, BarView, InitContext, RenderContext};
use cranky_primitives::geometry::Size;
use cranky_primitives::{BarName, Edge, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::VNodeKind;
use std::collections::HashMap;

/// Modules that render the size `render` is given, whether it is under 1000 pixels wide by the
/// guard the changelog tells a script to write, the width `sys.monitors.get` gives, and, in Lua,
/// how many times `refresh` ran.
fn size_readers() -> [Box<dyn AnyModulePort>; 2] {
    let lua = r#"
        local refreshes = 0
        function refresh() refreshes = refreshes + 1 end
        function render(monitor)
          local listed = sys.monitors.get("DP-1")
          local narrow = monitor.width ~= nil and monitor.width < 1000
          return ui.text({ text = tostring(monitor.width) .. "x" .. tostring(monitor.height)
            .. " " .. tostring(narrow)
            .. " " .. tostring(listed and listed.width) .. " " .. refreshes })
        end"#;
    let rhai = r#"
        fn text_of(length) { if length == () { "nil" } else { length.to_string() } }
        fn render(monitor) {
          let listed = sys.monitors.get("DP-1");
          let listed_width = if listed == () { () } else { listed.width };
          let narrow = monitor.width != () && monitor.width < 1000;
          ui.text(#{ text: text_of(monitor.width) + "x" + text_of(monitor.height)
            + " " + narrow.to_string()
            + " " + text_of(listed_width) })
        }"#;
    let lua = crate::adapters::lua::LuaModule::new("seen".into(), lua.to_string());
    let rhai = crate::adapters::rhai::RhaiModule::new("seen".into(), rhai).unwrap();
    [Box::new(lua), Box::new(rhai)]
}

fn text_of(module: &dyn AnyModulePort) -> String {
    let monitor = MonitorId::new("DP-1");
    let bar = BarView::new(BarName::main(), Edge::Top, 40);
    let node = module.render(&RenderContext::new(&monitor, &bar));
    let VNodeKind::Text { text } = node.kind() else {
        panic!("a text: {node:?}")
    };
    text.as_str().to_string()
}

fn tell_size(hub: &SignalHub, size: Size) {
    let sizes = HashMap::from([(MonitorId::new("DP-1"), size)]);
    hub.monitor_sizes_tx().send_replace(sizes);
}

#[test]
fn a_monitor_has_no_size_until_told_and_then_its_logical_size_in_both_engines() {
    let [lua, rhai] = size_readers();
    for (mut module, counted) in [(lua, [" 1", " 1", " 1"]), (rhai, ["", "", ""])] {
        let config = Config::default();
        let module_config = ModuleConfig::new("seen".into(), ModuleOptions::default());
        let bar = BarView::new(BarName::main(), Edge::Top, 40);
        module
            .init(&module_config, &InitContext::new(&config, &bar))
            .unwrap();
        let hub = hub_with_monitors();

        module.refresh(&hub, &[]);
        let unknown = text_of(module.as_ref());
        // A scaled output, then the same one turned a quarter.
        tell_size(&hub, Size::new(1280, 720));
        module.sync_monitors(&hub);
        let scaled = text_of(module.as_ref());
        tell_size(&hub, Size::new(720, 1280));
        module.sync_monitors(&hub);
        let turned = text_of(module.as_ref());

        assert_eq!(unknown, format!("nilxnil false nil{}", counted[0]));
        assert_eq!(scaled, format!("1280x720 false 1280{}", counted[1]));
        assert_eq!(turned, format!("720x1280 true 720{}", counted[2]));
    }
}
