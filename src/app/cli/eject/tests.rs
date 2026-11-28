use super::*;
use crate::app::cli::Command;
use crate::shared::embedded::{config, modules, styles};
use crate::test_utils::TestHome;
use std::path::{Path, PathBuf};

fn cli(args: &[&str]) -> Cli {
    Cli::try_parse_from(std::iter::once("cranky").chain(args.iter().copied())).unwrap()
}

/// Runs `cranky <args>` against `home` and returns what it printed.
fn eject(home: &TestHome, args: &[&str]) -> Result<String, EjectError> {
    let cli = cli(args);
    run(&cli, home.fresh_env(), ejecting(&cli, args))
}

/// The eject command `cli` parsed from `args`.
fn ejecting<'cli>(cli: &'cli Cli, args: &[&str]) -> &'cli Eject {
    let Command::Eject(command) = cli.command() else {
        panic!("{args:?} is not an eject command");
    };
    command
}

fn modules_dir(home: &TestHome) -> PathBuf {
    home.config_dir().as_path().join("modules")
}

fn styles_dir(home: &TestHome) -> PathBuf {
    home.config_dir().as_path().join("styles")
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn test_module_eject_writes_the_script_only_and_prints_its_path() {
    let home = TestHome::new("eject-module");

    let output = eject(&home, &["module", "eject", "clock"]).unwrap();

    let script = modules_dir(&home).join("clock.lua");
    assert_eq!(output, format!("{}\n", script.display()));
    assert_eq!(
        std::fs::read_to_string(script).unwrap(),
        modules::source("clock", "lua").unwrap()
    );
    assert!(!styles_dir(&home).exists());
}

#[test]
fn test_with_style_writes_the_style_sheet_of_the_same_name_too() {
    let home = TestHome::new("eject-with-style");

    eject(&home, &["module", "eject", "clock", "--with-style"]).unwrap();

    assert_eq!(names_in(&modules_dir(&home)), ["clock.lua"]);
    assert_eq!(
        std::fs::read_to_string(styles_dir(&home).join("clock.css")).unwrap(),
        styles::source("clock").unwrap()
    );
}

#[test]
fn test_engine_picks_the_script_flavour_and_lua_is_the_default() {
    let home = TestHome::new("eject-engine");

    eject(&home, &["module", "eject", "clock", "--engine", "rhai"]).unwrap();
    eject(&home, &["module", "eject", "bar"]).unwrap();

    assert_eq!(names_in(&modules_dir(&home)), ["bar.lua", "clock.rhai"]);
    assert_eq!(
        std::fs::read_to_string(modules_dir(&home).join("clock.rhai")).unwrap(),
        modules::source("clock", "rhai").unwrap()
    );
}

#[test]
fn test_all_ejects_every_builtin_module_in_one_flavour() {
    let home = TestHome::new("eject-all");

    eject(&home, &["module", "eject", "--all", "--with-style"]).unwrap();

    let expected = [
        "bar",
        "calendar",
        "clock",
        "metrics",
        "mpris",
        "systray",
        "workspace",
    ];
    let scripts: Vec<String> = expected.iter().map(|name| format!("{name}.lua")).collect();
    let sheets: Vec<String> = expected.iter().map(|name| format!("{name}.css")).collect();
    assert_eq!(names_in(&modules_dir(&home)), scripts);
    assert_eq!(names_in(&styles_dir(&home)), sheets);
}

#[test]
fn test_style_eject_writes_style_sheets_only_and_all_includes_the_base() {
    let home = TestHome::new("eject-style");

    eject(&home, &["style", "eject", "clock"]).unwrap();
    assert_eq!(names_in(&styles_dir(&home)), ["clock.css"]);
    assert!(!modules_dir(&home).exists());

    eject(&home, &["style", "eject", "--all", "--force"]).unwrap();
    let all: Vec<String> = styles::names().map(|name| format!("{name}.css")).collect();
    let mut sorted = all;
    sorted.sort();
    assert_eq!(names_in(&styles_dir(&home)), sorted);
    assert!(names_in(&styles_dir(&home)).contains(&"base.css".to_owned()));
}

#[test]
fn test_an_existing_file_is_kept_and_nothing_else_is_written() {
    let home = TestHome::new("eject-refuse");
    let mine = modules_dir(&home).join("bar.lua");
    write(&mine, "-- mine");

    let error = eject(&home, &["module", "eject", "clock", "bar"]).unwrap_err();

    assert!(
        matches!(&error, EjectError::Exists(paths) if paths.as_slice() == std::slice::from_ref(&mine))
    );
    assert!(error.to_string().contains("--force"), "{error}");
    assert_eq!(std::fs::read_to_string(mine).unwrap(), "-- mine");
    assert_eq!(names_in(&modules_dir(&home)), ["bar.lua"]);
}

#[test]
fn test_force_replaces_an_existing_file() {
    let home = TestHome::new("eject-force");
    let mine = modules_dir(&home).join("clock.lua");
    write(&mine, "-- mine");

    eject(&home, &["module", "eject", "clock", "--force"]).unwrap();

    assert_eq!(
        std::fs::read_to_string(mine).unwrap(),
        modules::source("clock", "lua").unwrap()
    );
}

#[test]
fn test_an_unknown_name_lists_the_valid_ones_and_writes_nothing() {
    let home = TestHome::new("eject-unknown");

    let error = eject(&home, &["module", "eject", "clock", "nope", "nada"]).unwrap_err();

    let text = error.to_string();
    assert!(text.contains("nope, nada"), "{text}");
    assert!(text.contains("calendar, clock, metrics"), "{text}");
    assert!(!modules_dir(&home).exists());
}

#[test]
fn test_a_module_the_user_wrote_is_not_a_builtin() {
    let home = TestHome::new("eject-user-only");
    write(&modules_dir(&home).join("mine.lua"), "-- mine");

    let error = eject(&home, &["module", "eject", "mine"]).unwrap_err();

    assert!(matches!(error, EjectError::Unknown { .. }));
}

#[test]
fn test_an_engine_without_the_module_lists_that_engines_names() {
    let home = TestHome::new("eject-engine-names");
    let assets = home.assets_path();
    write(&assets.join("widgets/lua-only.lua"), "-- lua");
    let assets = assets.to_str().unwrap();

    let lua = eject(
        &home,
        &["--assets-dir", assets, "module", "eject", "lua-only"],
    );
    let rhai = eject(
        &home,
        &[
            "--assets-dir",
            assets,
            "module",
            "eject",
            "lua-only",
            "--engine",
            "rhai",
        ],
    );

    assert!(lua.is_ok());
    assert!(matches!(rhai, Err(EjectError::Unknown { .. })));
}

#[test]
fn test_the_copy_is_the_one_the_assets_dir_holds_before_the_binary() {
    let home = TestHome::new("eject-assets");
    let assets = home.assets_path();
    write(&assets.join("widgets/clock.lua"), "-- from assets");
    write(&assets.join("styles/clock.css"), "/* from assets */");

    eject(
        &home,
        &[
            "--assets-dir",
            assets.to_str().unwrap(),
            "module",
            "eject",
            "clock",
            "--with-style",
        ],
    )
    .unwrap();

    assert_eq!(
        std::fs::read_to_string(modules_dir(&home).join("clock.lua")).unwrap(),
        "-- from assets"
    );
    assert_eq!(
        std::fs::read_to_string(styles_dir(&home).join("clock.css")).unwrap(),
        "/* from assets */"
    );
}

#[test]
fn test_config_eject_writes_the_default_config_where_the_bar_reads_it() {
    let home = TestHome::new("eject-config");

    let output = eject(&home, &["config", "eject"]).unwrap();

    let file = home.config_dir().as_path().join("config.toml");
    assert_eq!(output, format!("{}\n", file.display()));
    assert_eq!(std::fs::read_to_string(file).unwrap(), config::source());
}

#[test]
fn test_config_eject_follows_the_config_option_and_refuses_to_overwrite() {
    let home = TestHome::new("eject-config-flag");
    let target = home.path().join("elsewhere/mine.toml");
    let target_arg = target.to_str().unwrap();

    eject(&home, &["--config", target_arg, "config", "eject"]).unwrap();
    write(&target, "# mine");
    let error = eject(&home, &["--config", target_arg, "config", "eject"]).unwrap_err();

    assert!(matches!(error, EjectError::Exists(_)));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "# mine");
    eject(
        &home,
        &["--config", target_arg, "config", "eject", "--force"],
    )
    .unwrap();
    assert_eq!(std::fs::read_to_string(target).unwrap(), config::source());
    assert!(!home.config_dir().as_path().join("config.toml").exists());
}

#[test]
fn test_the_same_name_given_twice_is_written_once() {
    let home = TestHome::new("eject-duplicate");

    let output = eject(&home, &["module", "eject", "clock", "clock"]).unwrap();

    assert_eq!(output.lines().count(), 1);
}
