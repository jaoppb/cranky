//! The warning for a module that uses a deprecated name.
use super::super::ModuleRegistry;
use cranky_config::domain::{Config, ModuleConfig};
use cranky_primitives::{BarName, ModuleName, ModuleOptions};

/// What loading the user module `old` in two bars logs.
fn logs_of_loading_twice() -> String {
    let home = cranky_test_utils::TestHome::new("registry-deprecations");
    let dir = home.config_dir().as_path().join("modules");
    std::fs::create_dir_all(&dir).unwrap();
    let script = "function render() return ui.text(bar.name) end";
    std::fs::write(dir.join("old.lua"), script).unwrap();
    let registry = ModuleRegistry::new(home.env());
    let config = ModuleConfig::new(ModuleName::new("old"), ModuleOptions::default());
    cranky_test_utils::capture_logs(|| {
        for bar in ["main", "side"] {
            let name = BarName::new(bar).unwrap();
            let loaded = registry.instantiate_module(&config, (&Config::default(), &name));
            assert!(loaded.is_ok(), "{bar}");
        }
    })
}

#[test]
fn a_module_using_an_old_name_is_warned_about_once_however_often_it_loads() {
    let logs = logs_of_loading_twice();

    let said = "module `old` uses `bar`, deprecated and gone in v0.26.0: use `surface`";
    assert_eq!(logs.matches(said).count(), 1, "{logs}");
}
