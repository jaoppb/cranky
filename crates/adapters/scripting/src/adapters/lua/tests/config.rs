//! The `config` table a Lua module reads: the bar's root settings and the module's options.
use super::support::text_of;
use crate::adapters::lua::LuaModule;
use cranky_config::domain::{BarConfig, BarSize, BarsConfig, Config, ModuleConfig};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{DynamicValue, ModuleOptions, MonitorId};

const CONFIG_SOURCE: &str = r#"
    seen = config.root.name .. "|" .. config.root.height .. "|" .. config.module.label .. "|"
        .. config.options.label .. "|" .. tostring(config.module == config.options)
    config = nil
    function render(monitor) return ui.text(seen) end
"#;

fn labelled_config() -> ModuleConfig {
    let options = std::collections::HashMap::from([(
        "label".to_string(),
        DynamicValue::String("hi".to_string()),
    )]);
    ModuleConfig::new("configured".into(), ModuleOptions::new(options))
}

#[test]
fn test_lua_config_holds_the_root_settings_and_the_module_options() {
    let full_config = Config::default().with_bars(BarsConfig::new(vec![
        BarConfig::default().with_size(BarSize::Pixels(42)),
    ]));
    let mut module = LuaModule::new("configured".to_string(), CONFIG_SOURCE.to_string());
    module
        .init_in_main_bar(&labelled_config(), &full_config)
        .unwrap();
    assert_eq!(
        text_of(&module.render_on(&MonitorId::new("DP-1"))),
        "bar|42|hi|hi|true"
    );
}

#[test]
fn test_lua_config_is_created_again_when_the_script_removed_it() {
    let full_config = Config::default().with_bars(BarsConfig::new(vec![
        BarConfig::default().with_size(BarSize::Pixels(42)),
    ]));
    let mut module = LuaModule::new("configured".to_string(), CONFIG_SOURCE.to_string());
    module
        .init_in_main_bar(&labelled_config(), &full_config)
        .unwrap();
    module
        .init_in_main_bar(&labelled_config(), &full_config)
        .unwrap();
    let rendered = text_of(&module.render_on(&MonitorId::new("DP-1")));
    assert!(rendered.ends_with("|hi|hi|true"), "{rendered}");
}

#[test]
fn test_lua_config_that_is_no_table_fails_the_next_init() {
    let mut module = LuaModule::new("configured".to_string(), "config = 5".to_string());
    module
        .init_in_main_bar(&labelled_config(), &Config::default())
        .unwrap();
    let error = module.init_in_main_bar(&labelled_config(), &Config::default());
    assert!(
        matches!(&error, Err(cranky_module_runtime::ports::ModuleInitError::ScriptError(message)) if message.contains("integer to table")),
        "{error:?}"
    );
}

#[test]
fn test_lua_config_options_hold_a_null_option_as_nil() {
    let options = std::collections::HashMap::from([("label".to_string(), DynamicValue::Null)]);
    let config = ModuleConfig::new("nulled".into(), ModuleOptions::new(options));
    let source = r#"
        seen = tostring(config.options.label == nil) .. "|" .. (config.options.label or "fallback")
        function render(monitor) return ui.text(seen) end
    "#;
    let mut module = LuaModule::new("nulled".to_string(), source.to_string());
    module
        .init_in_main_bar(&config, &Config::default())
        .unwrap();
    assert_eq!(
        text_of(&module.render_on(&MonitorId::new("DP-1"))),
        "true|fallback"
    );
}
