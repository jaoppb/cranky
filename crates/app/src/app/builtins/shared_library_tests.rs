//! Tests of the `icons` and `sliders` builtin libraries, imported by a probe module in each
//! engine, and of the sheets the quick-actions panel draws them with.

use super::tests::{get_test_env, init_builtin, render_on};
use super::*;
use cranky_config::domain::{EngineId, EngineSelection, ModuleConfig};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{ModuleName, ModuleOptions, MonitorId};
use cranky_render::styling::domain::StyleSheetName;
use cranky_render::vdom::domain::{VNode, VNodeKind};
use cranky_test_utils::TestHome;

const ENGINES: [&str; 2] = ["lua", "rhai"];

/// The tree of a user module whose script, in `engine`, is `script`.
fn probe(engine: &str, script: &str) -> VNode {
    let home = TestHome::new("shared-libraries");
    let modules = home.config_dir().modules_dir();
    std::fs::create_dir_all(&modules).unwrap();
    std::fs::write(modules.join(format!("probe.{engine}")), script).unwrap();
    let name = ModuleName::new("probe");
    let pin = EngineSelection::Explicit(EngineId::new(engine));
    let mut module = BuiltinModules::find_module(&name, &pin, &home.env()).unwrap();
    let config = ModuleConfig::new(name, ModuleOptions::default());
    module
        .init_in_main_bar(&config, &cranky_config::domain::Config::default())
        .unwrap();
    module.render_on(&MonitorId::new("DP-1"))
}

/// The text the probe of `engine` renders from the Lua or Rhai `expression` over `icons`.
fn glyph(engine: &str, expression: (&str, &str)) -> String {
    let (lua, rhai) = expression;
    let script = if engine == "lua" {
        format!(
            "local icons = require(\"icons\")\n\
             function render(monitor) return ui.text(icons.{lua}) end"
        )
    } else {
        format!("import \"icons\" as icons;\nfn render(monitor) {{ ui.text(icons::{rhai}) }}")
    };
    text_of(&probe(engine, &script)).to_owned()
}

#[test]
fn test_the_volume_glyph_follows_the_device_the_mute_and_the_level() {
    let cases = [
        ("sink", false, 0, "󰕿"),
        ("sink", false, 33, "󰕿"),
        ("sink", false, 34, "󰖀"),
        ("sink", false, 67, "󰕾"),
        ("sink", false, 130, "󰕾"),
        ("sink", true, 50, "󰖁"),
        ("source", false, 0, "󰍬"),
        ("source", false, 100, "󰍬"),
        ("source", true, 50, "󰍭"),
    ];
    for engine in ENGINES {
        for (device, muted, level, expected) in cases {
            let lua = format!("volume(\"{device}\", {muted}, {level})");
            let rhai = format!("volume(sys, \"{device}\", {muted}, {level})");
            assert_eq!(glyph(engine, (&lua, &rhai)), expected, "{engine}: {lua}");
        }
    }
}

#[test]
fn test_the_brightness_glyph_follows_the_percent() {
    let cases = [
        (1, "󰃞"),
        (33, "󰃞"),
        (34, "󰃟"),
        (66, "󰃟"),
        (67, "󰃠"),
        (100, "󰃠"),
    ];
    for engine in ENGINES {
        for (percent, expected) in cases {
            let lua = format!("brightness({percent})");
            let rhai = format!("brightness(sys, {percent})");
            assert_eq!(
                glyph(engine, (&lua, &rhai)),
                expected,
                "{engine}: {percent}"
            );
        }
    }
}

/// A slider row from 5 at 25, calling `moved`, between two texts, in each engine.
const ROWS: [(&str, &str); 2] = [
    (
        "lua",
        r#"local sliders = require("sliders")
function render(monitor)
    local slider = sliders.slider(25, 5, ui.action.call("moved"))
    return sliders.slider_row(ui.text("icon"), slider, ui.text("value"))
end"#,
    ),
    (
        "rhai",
        r#"import "sliders" as sliders;
fn render(monitor) {
    let slider = sliders::slider(ui, 25, 5, ui.action.script_call("moved"));
    sliders::slider_row(ui, ui.text("icon"), slider, ui.text("value"))
}"#,
    ),
];

#[test]
fn test_a_slider_row_is_a_card_of_the_icon_the_slider_and_the_value_in_order() {
    for (engine, script) in ROWS {
        let row = probe(engine, script);

        assert_eq!(classes(&row), ["card", "row"], "{engine}");
        let [icon, slider, value] = row.children() else {
            panic!("three nodes: {row:?}");
        };
        assert_eq!(classes(slider), ["slider"], "{engine}");
        let texts = [text_of(icon), text_of(value)];
        assert_eq!(texts, ["icon", "value"], "{engine}");
    }
}

#[test]
fn test_a_shared_slider_runs_from_its_minimum_to_100_and_calls_its_action() {
    for (engine, script) in ROWS {
        let row = probe(engine, script);

        let slider = row.children().get(1).expect("a slider");
        let VNodeKind::Progress {
            value,
            slider: Some(spec),
            ..
        } = slider.kind()
        else {
            panic!("a slider: {slider:?}");
        };
        let range = (spec.range().min(), spec.range().max());
        assert_eq!(range, (5.0, 100.0), "{engine}");
        assert!((value.value() - 20.0 / 95.0).abs() < 0.001, "{engine}");
        let action = format!("{:?}", spec.on_change());
        assert!(action.contains("moved"), "{engine}: {action}");
    }
}

/// The text of the text node `node`.
fn text_of(node: &VNode) -> &str {
    let VNodeKind::Text { text } = node.kind() else {
        panic!("a text: {node:?}");
    };
    text.as_str()
}

/// The class names of `node`, in order.
fn classes(node: &VNode) -> Vec<String> {
    node.class_names()
        .map_or_default(|names| names.iter().map(ToString::to_string).collect::<Vec<_>>())
}

#[test]
fn test_the_panel_loads_the_shared_sheets_before_its_own() {
    for engine in ENGINES {
        let module = init_builtin(
            &get_test_env(),
            ("quick_actions", engine),
            ModuleOptions::default(),
        );

        let sheets: Vec<&str> = module.styles().iter().map(StyleSheetName::as_str).collect();

        assert_eq!(sheets, ["card", "slider", "quick_actions"], "{engine}");
        assert!(
            !render_on(module.as_ref(), "DP-1").children().is_empty(),
            "{engine}"
        );
    }
}
