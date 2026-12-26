//! Tests of `sys.format.remark` and `config.remarks`, each with a Lua and a Rhai module.

use super::tests::{collect_texts, get_test_env, render_on};
use super::*;
use cranky_config::domain::{
    Config, EngineId, EngineSelection, ModuleConfig, RemarkSeed, Remarks, Wording,
};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{ModuleName, ModuleOptions};

const LUA: &str = r#"
function render(monitor)
    return ui.flex({ children = {
        ui.text(sys.format.remark("battery 12%.", "you knew.")),
        ui.text(sys.format.remark("nothing playing", { "good.", "at last." })),
        ui.text(tostring(config.remarks)),
    } })
end
"#;

const RHAI: &str = r#"
fn render(monitor) {
    ui.flex(#{ children: [
        ui.text(sys.format.remark("battery 12%.", "you knew.")),
        ui.text(sys.format.remark("nothing playing", ["good.", "at last."])),
        ui.text(config.remarks.to_string()),
    ] })
}
"#;

/// What the script of `engine` draws under `wording`, initialised one configuration after the
/// other when `wordings` holds more than one.
fn drawn(engine: &str, source: &str, wordings: &[Wording]) -> Vec<String> {
    let env = get_test_env();
    let modules = env.config_dir().as_path().join("modules");
    std::fs::create_dir_all(&modules).unwrap();
    std::fs::write(modules.join(format!("wry.{engine}")), source).unwrap();
    let selection = EngineSelection::Explicit(EngineId::new(engine));
    let name = ModuleName::new("wry");
    let mut module = BuiltinModules::find_module(&name, &selection, &env).unwrap();
    let config = ModuleConfig::new(name, ModuleOptions::default()).with_engine(selection);
    for wording in wordings {
        module
            .init_in_main_bar(&config, &Config::default().with_wording(*wording))
            .unwrap();
    }
    let mut texts = Vec::new();
    collect_texts(&render_on(module.as_ref(), "DP-1"), &mut texts);
    texts
}

#[test]
fn test_remarks_follow_the_configuration_in_both_engines() {
    let shown = Wording::default();
    let hidden = shown.with_remarks(Remarks::Hidden);
    for (engine, source) in [("lua", LUA), ("rhai", RHAI)] {
        assert_eq!(
            drawn(engine, source, &[shown]),
            ["battery 12%. you knew.", "nothing playing. good.", "true"],
            "{engine}"
        );
        assert_eq!(
            drawn(engine, source, &[shown, hidden]),
            ["battery 12%.", "nothing playing", "false"],
            "{engine}"
        );
    }
}

#[test]
fn test_both_engines_pick_the_same_remark_of_a_list_from_the_same_seed() {
    let picks: Vec<String> = (0..16)
        .map(|seed| {
            let wording = [Wording::default().with_seed(RemarkSeed::Rolled(seed))];
            let lua = drawn("lua", LUA, &wording);
            assert_eq!(lua, drawn("rhai", RHAI, &wording));
            lua[1].clone()
        })
        .collect();
    assert!(picks.iter().any(|text| text == "nothing playing. good."));
    assert!(picks.iter().any(|text| text == "nothing playing. at last."));
}

/// The error `init` of a module of `engine` calling `sys.format.remark` with `arguments` fails
/// with.
fn remark_error(engine: &str, arguments: &str) -> String {
    let source = match engine {
        "lua" => format!("function init() sys.format.remark({arguments}) end"),
        _ => format!("fn init() {{ sys.format.remark({arguments}); }}"),
    };
    let env = get_test_env();
    let modules = env.config_dir().as_path().join("modules");
    std::fs::create_dir_all(&modules).unwrap();
    std::fs::write(modules.join(format!("wry.{engine}")), source).unwrap();
    let selection = EngineSelection::Explicit(EngineId::new(engine));
    let name = ModuleName::new("wry");
    let mut module = BuiltinModules::find_module(&name, &selection, &env).unwrap();
    let config = ModuleConfig::new(name, ModuleOptions::default()).with_engine(selection);
    module
        .init_in_main_bar(&config, &Config::default())
        .unwrap_err()
        .to_string()
}

#[test]
fn test_a_wrong_argument_is_a_script_error_naming_the_call_in_both_engines() {
    let cases = [
        ("1, \"you knew.\"", "expected fact to be a string"),
        (
            "\"low\", 1",
            "expected remark to be a string or a list of strings",
        ),
    ];
    for (arguments, wanted) in cases {
        for engine in ["lua", "rhai"] {
            let error = remark_error(engine, arguments);
            assert!(error.contains(wanted), "{engine}: {error}");
        }
    }
}
