//! `config.bars` lists the configured bar names, sorted, in a Lua and in a Rhai script.
use cranky_config::domain::{BarConfig, BarsConfig, Config, ModuleConfig};
use cranky_module_runtime::ports::AnyModulePort;
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{BarName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::{VNode, VNodeKind};

fn config(names: &[&str]) -> Config {
    let bars = names
        .iter()
        .map(|name| BarConfig::named(BarName::new(name).unwrap()))
        .collect();
    Config::default().with_bars(BarsConfig::new(bars))
}

/// The text each engine renders after `init` under `config`: `config.bars` joined by `,`.
fn listed(config: &Config) -> [String; 2] {
    let lua = crate::adapters::lua::LuaModule::new(
        "bars".into(),
        r#"local seen function init() seen = table.concat(config.bars, ",") end
           function render(monitor) return ui.text({ text = seen }) end"#
            .to_string(),
    );
    let rhai = crate::adapters::rhai::RhaiModule::new(
        "bars".into(),
        r#"let seen = ""; fn init() { for name in config.bars { seen += if seen == "" { name } else { "," + name }; } }
           fn render(monitor) { ui.text(#{ text: seen }) }"#,
    )
    .unwrap();
    let modules: [Box<dyn AnyModulePort>; 2] = [Box::new(lua), Box::new(rhai)];
    modules.map(|mut module| {
        let module_config = ModuleConfig::new("bars".into(), ModuleOptions::default());
        module.init_in_main_bar(&module_config, config).unwrap();
        text_of(&module.render_on(&MonitorId::new("DP-1")))
    })
}

fn text_of(node: &VNode) -> String {
    let VNodeKind::Text { text } = node.kind() else {
        panic!("a text: {node:?}")
    };
    text.as_str().to_string()
}

#[test]
fn test_config_bars_lists_every_configured_bar_sorted_in_both_engines() {
    let [lua, rhai] = listed(&config(&["top", "drawer"]));
    assert_eq!(lua, "drawer,top");
    assert_eq!(rhai, "drawer,top");
}

#[test]
fn test_config_bars_lists_the_default_bar_when_none_is_configured() {
    let [lua, rhai] = listed(&Config::default());
    assert_eq!(lua, "main");
    assert_eq!(rhai, "main");
}
