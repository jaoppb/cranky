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
    local control = sliders.control(25, 5, ui.action.call("moved"))
    return sliders.row("TITLE", ui.text("icon"), control, ui.text("value"))
end"#,
    ),
    (
        "rhai",
        r#"import "sliders" as sliders;
fn render(monitor) {
    let control = sliders::control(ui, 25, 5, ui.action.script_call("moved"));
    sliders::row(ui, "TITLE", ui.text("icon"), control, ui.text("value"))
}"#,
    ),
];

/// The band and the body of the card `card`.
fn band_and_body(card: &VNode) -> (&VNode, &VNode) {
    let [band, body] = card.children() else {
        panic!("a band and a body: {card:?}");
    };
    (band, body)
}

/// The icon and the control in the body of the slider row `card`.
fn icon_and_control(card: &VNode) -> (&VNode, &VNode) {
    let [row] = band_and_body(card).1.children() else {
        panic!("one row: {card:?}");
    };
    let [icon, control] = row.children() else {
        panic!("an icon and a control: {row:?}");
    };
    (icon, control)
}

#[test]
fn test_a_slider_row_is_a_card_with_the_title_and_the_value_in_its_band() {
    for (engine, script) in ROWS {
        let card = probe(engine, script);
        let (band, body) = band_and_body(&card);
        let (icon, control) = icon_and_control(&card);
        let [title, trailing] = band.children() else {
            panic!("a title and a value: {band:?}");
        };

        assert_eq!(classes(&card), ["card", "banded"], "{engine}");
        assert_eq!(classes(band), ["band"], "{engine}");
        assert_eq!(classes(body), ["body"], "{engine}");
        assert_eq!(classes(control), ["slider"], "{engine}");
        let value = trailing.children().first().expect("a value");
        let texts = [text_of(title), text_of(value), text_of(icon)];
        assert_eq!(texts, ["TITLE", "value", "icon"], "{engine}");
    }
}

#[test]
fn test_a_shared_slider_runs_from_its_minimum_to_100_and_calls_its_action() {
    for (engine, script) in ROWS {
        let card = probe(engine, script);

        let slider = icon_and_control(&card).1;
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

        let styles = module.style_sheets();
        let sheets: Vec<&str> = styles.iter().map(StyleSheetName::as_str).collect();

        assert_eq!(
            sheets,
            ["card", "parts", "slider", "quick_actions"],
            "{engine}"
        );
        assert!(
            !render_on(module.as_ref(), "DP-1").children().is_empty(),
            "{engine}"
        );
    }
}

/// A band with and without trailing nodes, an icon plate with and without a class and a click,
/// and a muted control, in each engine.
const PARTS: [(&str, &str); 2] = [
    (
        "lua",
        r#"local parts = require("parts")
local sliders = require("sliders")
function render(monitor)
    return ui.flex({ children = {
        parts.band("ALONE"),
        parts.icon_plate("", "a"),
        parts.icon_plate("muted", "b", ui.action.call("pressed")),
        sliders.control(1, 0, ui.action.call("moved"), "muted"),
    } })
end"#,
    ),
    (
        "rhai",
        r#"import "parts" as parts;
import "sliders" as sliders;
fn render(monitor) {
    ui.flex(#{ children: [
        parts::band(ui, "ALONE"),
        parts::icon_plate(ui, "", "a", ()),
        parts::icon_plate(ui, "muted", "b", ui.action.script_call("pressed")),
        sliders::control(ui, 1, 0, ui.action.script_call("moved"), "muted"),
    ] })
}"#,
    ),
];

#[test]
fn test_the_parts_take_their_optional_arguments() {
    for (engine, script) in PARTS {
        let tree = probe(engine, script);
        let [band, plain, muted, control] = tree.children() else {
            panic!("four parts: {tree:?}");
        };

        assert_eq!(band.children().len(), 1, "{engine}: no trailing box");
        assert_eq!(classes(plain), ["icon"], "{engine}");
        assert_eq!(classes(muted), ["icon", "muted"], "{engine}");
        assert_eq!(classes(control), ["slider", "muted"], "{engine}");
        assert!(plain.on_click().is_none(), "{engine}");
        let click = format!("{:?}", muted.on_click());
        assert!(click.contains("pressed"), "{engine}: {click}");
    }
}
