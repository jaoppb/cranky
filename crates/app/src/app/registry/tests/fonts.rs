//! The warning for the fonts the loaded sheets name and no installed font provides.
use super::super::ModuleRegistry;
use cranky_config::ports::FontValidatorPort;
use cranky_module_runtime::ports::LibraryRecord;
use cranky_render::styling::domain::StyleSheetName;

/// Finds only the family `Installed`.
struct OnlyInstalled;

impl FontValidatorPort for OnlyInstalled {
    fn is_valid_family(&self, family: &str) -> bool {
        family == "Installed"
    }
}

/// What loading the sheets of `styles` twice logs, with `sheets` in the user's styles
/// directory as `(name, css)`.
fn logs_of_loading(sheets: &[(&str, &str)], styles: &[&str]) -> String {
    let home = cranky_test_utils::TestHome::new("registry-fonts");
    let dir = home.config_dir().as_path().join("styles");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, css) in sheets {
        std::fs::write(dir.join(format!("{name}.css")), css).unwrap();
    }
    let registry = ModuleRegistry::new(home.env()).with_font_validator(OnlyInstalled);
    let names: Vec<StyleSheetName> = styles
        .iter()
        .map(|name| StyleSheetName::new(*name).unwrap())
        .collect();
    cranky_test_utils::capture_logs(|| {
        for _ in 0..2 {
            let _resolver =
                registry.create_style_resolver_for_module(&names, LibraryRecord::default());
        }
    })
}

fn warnings(logs: &str) -> Vec<&str> {
    logs.lines()
        .filter(|line| line.contains("Font family is not installed"))
        .collect()
}

#[test]
fn each_missing_family_is_warned_about_once() {
    let base = "* { --font-family: \"Absent\"; }";
    let probe = ".a { font-family: \"Absent\"; } .b { font-family: Typo; }";
    let logs = logs_of_loading(&[("base", base), ("probe", probe)], &["probe"]);
    let warned = warnings(&logs);
    assert_eq!(warned.len(), 2, "{logs}");
    assert!(warned.iter().any(|line| line.contains("Absent")), "{logs}");
    assert!(warned.iter().any(|line| line.contains("Typo")), "{logs}");
}

#[test]
fn an_installed_or_generic_family_is_not_warned_about() {
    let base = "* { --font-family: \"Installed\"; } .a { font-family: monospace; }";
    let logs = logs_of_loading(&[("base", base)], &[]);
    assert!(warnings(&logs).is_empty(), "{logs}");
}

/// The built-in `base` names the default font, so a machine without it is told.
#[test]
fn the_built_in_default_is_checked() {
    let logs = logs_of_loading(&[], &[]);
    let warned = warnings(&logs);
    assert_eq!(warned.len(), 1, "{logs}");
    assert!(
        warned
            .iter()
            .all(|line| line.contains("MartianMono Nerd Font Mono"))
    );
}
