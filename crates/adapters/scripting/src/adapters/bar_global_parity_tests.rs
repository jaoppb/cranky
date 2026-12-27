//! The `bar` global of a surface at the centre, which has no edge, in a Lua and in a Rhai script.
use cranky_config::domain::{Config, ModuleConfig};
use cranky_module_runtime::ports::{AnyModulePort, BarView, InitContext, RenderContext};
use cranky_primitives::{BarName, Edge, ModuleOptions, MonitorId, Orientation};
use cranky_render::vdom::domain::{VNode, VNodeKind};

/// The text each engine renders in `bar`: its `edge`, or `none`, then its `orientation`.
fn seen_in(bar: &BarView) -> [String; 2] {
    let lua = crate::adapters::lua::LuaModule::new(
        "seen".into(),
        r#"function render(monitor)
             return ui.text({ text = (bar.edge or "none") .. " " .. bar.orientation })
           end"#
            .to_string(),
    );
    let rhai = crate::adapters::rhai::RhaiModule::new(
        "seen".into(),
        r#"fn render(monitor) {
             let edge = if bar.edge == () { "none" } else { bar.edge };
             ui.text(#{ text: edge + " " + bar.orientation })
           }"#,
    )
    .unwrap();
    let modules: [Box<dyn AnyModulePort>; 2] = [Box::new(lua), Box::new(rhai)];
    modules.map(|module| rendered(module, bar))
}

/// The text `module` renders after `init` in `bar`.
fn rendered(mut module: Box<dyn AnyModulePort>, bar: &BarView) -> String {
    let config = Config::default();
    let module_config = ModuleConfig::new("seen".into(), ModuleOptions::default());
    module
        .init(&module_config, &InitContext::new(&config, bar))
        .unwrap();
    let monitor = MonitorId::new("DP-1");
    text_of(&module.render(&RenderContext::new(&monitor, bar)))
}

fn text_of(node: &VNode) -> String {
    let VNodeKind::Text { text } = node.kind() else {
        panic!("a text: {node:?}")
    };
    text.as_str().to_string()
}

#[test]
fn a_centred_surface_has_no_edge_in_both_engines() {
    let centred = BarView::new(BarName::main(), Edge::Top, 0).centred(Orientation::Vertical);

    assert_eq!(seen_in(&centred), ["none vertical", "none vertical"]);
}

#[test]
fn a_surface_on_an_edge_names_it_in_both_engines() {
    let left = BarView::new(BarName::main(), Edge::Left, 40);

    assert_eq!(seen_in(&left), ["left vertical", "left vertical"]);
}
