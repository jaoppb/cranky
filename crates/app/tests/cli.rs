//! The command line of the `cranky` binary, run as a process: the options and variables that
//! choose the configuration file, before anything reaches Wayland.
//!
//! A config file that does not exist stops the boot at the configuration, so these cases need no
//! compositor and the message names the path that won.

use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(test)]
/// Runs `cranky` with `args` and the `CRANKY_*` variables in `variables`, in a throwaway
/// `HOME` of its own that is removed afterwards.
fn cranky(args: &[&str], variables: &[(&str, &str)]) -> Output {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let home =
        std::env::temp_dir().join(format!("cranky-cli-test-{}-{sequence}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cranky"))
        .args(args)
        .env_clear()
        .env("HOME", &home)
        .env("XDG_RUNTIME_DIR", &home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_STATE_HOME", home.join("state"))
        .envs(variables.iter().copied())
        .output()
        .unwrap();
    std::fs::remove_dir_all(&home).unwrap();
    output
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn test_the_flag_wins_over_the_variable() {
    let output = cranky(
        &["--config", "/nonexistent/flag.toml"],
        &[("CRANKY_CONFIG", "/nonexistent/variable.toml")],
    );

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("/nonexistent/flag.toml"),
        "{}",
        stderr(&output)
    );
    assert!(
        !stderr(&output).contains("variable.toml"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_the_variable_wins_over_the_xdg_location() {
    let output = cranky(&[], &[("CRANKY_CONFIG", "/nonexistent/variable.toml")]);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("/nonexistent/variable.toml"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_the_flag_is_valid_after_the_command() {
    let output = cranky(&["run", "--config", "/nonexistent/flag.toml"], &[]);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("/nonexistent/flag.toml"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_an_explicit_file_that_does_not_exist_is_an_error_not_the_default_config() {
    let output = cranky(&["--config", "/nonexistent/config.toml"], &[]);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        !stderr(&output).contains("Display server connection failed"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_an_empty_variable_falls_through_to_the_xdg_location() {
    // The XDG file is missing too, so the bundled default loads and the boot reaches Wayland.
    let output = cranky(&[], &[("CRANKY_CONFIG", ""), ("CRANKY_INSTANCE", "dev")]);

    assert!(
        stderr(&output).contains("Display server connection failed"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_a_relative_flag_is_made_absolute() {
    let output = cranky(&["--config", "relative/config.toml"], &[]);

    let message = stderr(&output);
    let expected: PathBuf = std::env::current_dir()
        .unwrap()
        .join("relative/config.toml");
    assert!(message.contains(expected.to_str().unwrap()), "{message}");
}

#[test]
fn test_an_invalid_instance_is_a_usage_error() {
    let output = cranky(&["--instance", "a/b"], &[]);

    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("--instance"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_version_and_help_succeed() {
    for flag in ["--version", "--help"] {
        let output = cranky(&[flag], &[]);
        assert_eq!(output.status.code(), Some(0), "{flag}");
        assert!(!output.stdout.is_empty(), "{flag}");
    }
}

#[test]
fn test_an_invalid_instance_variable_is_a_usage_error() {
    let output = cranky(&[], &[("CRANKY_INSTANCE", "a/b")]);

    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("--instance"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_a_valid_instance_variable_is_accepted() {
    // Parsing passes, so the boot goes on to Wayland, which is not there.
    let output = cranky(&[], &[("CRANKY_INSTANCE", "dev")]);

    assert!(
        stderr(&output).contains("Display server connection failed"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_the_instance_flag_wins_over_the_variable() {
    let output = cranky(&["--instance", "dev"], &[("CRANKY_INSTANCE", "a/b")]);

    assert!(
        stderr(&output).contains("Display server connection failed"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_the_assets_dir_flag_wins_over_the_variable_and_must_exist() {
    let output = cranky(
        &["--assets-dir", "/nonexistent/flag"],
        &[("CRANKY_ASSETS_DIR", "/nonexistent/variable")],
    );

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("/nonexistent/flag"),
        "{}",
        stderr(&output)
    );
    assert!(
        !stderr(&output).contains("/nonexistent/variable"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_the_assets_dir_variable_is_read_and_the_flag_is_valid_after_the_command() {
    let from_variable = cranky(&[], &[("CRANKY_ASSETS_DIR", "/nonexistent/variable")]);
    let after_command = cranky(&["run", "--assets-dir", "/nonexistent/flag"], &[]);

    assert_eq!(from_variable.status.code(), Some(1));
    assert!(stderr(&from_variable).contains("/nonexistent/variable"));
    assert_eq!(after_command.status.code(), Some(1));
    assert!(stderr(&after_command).contains("/nonexistent/flag"));
}

#[test]
fn test_an_empty_assets_dir_variable_counts_as_not_given() {
    // No assets directory is not an error, so the boot reaches Wayland.
    let output = cranky(
        &[],
        &[("CRANKY_ASSETS_DIR", ""), ("CRANKY_INSTANCE", "dev")],
    );

    assert!(
        stderr(&output).contains("Display server connection failed"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_an_assets_dir_that_exists_lets_the_boot_reach_wayland() {
    let dir = std::env::temp_dir();
    let output = cranky(
        &["--assets-dir", dir.to_str().unwrap(), "--instance", "dev"],
        &[],
    );

    assert!(
        stderr(&output).contains("Display server connection failed"),
        "{}",
        stderr(&output)
    );
}

#[cfg(test)]
fn paths_json(args: &[&str], variables: &[(&str, &str)]) -> serde_json::Value {
    let output = cranky(args, variables);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(output.stderr.is_empty(), "{}", stderr(&output));
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn test_config_paths_names_the_rule_behind_each_path_without_a_compositor() {
    let document = paths_json(&["config", "paths", "--json"], &[]);

    assert_eq!(document["config_file"]["origin"], "default");
    assert_eq!(document["config_dir"]["origin"], "xdg");
    assert_eq!(document["assets_dir"]["origin"], "unset");

    let document = paths_json(
        &["config", "paths", "--json"],
        &[
            ("CRANKY_CONFIG", "/nonexistent/dev.toml"),
            ("CRANKY_ASSETS_DIR", "/nonexistent/assets"),
        ],
    );
    assert_eq!(document["config_file"]["origin"], "env");
    assert_eq!(document["config_file"]["path"], "/nonexistent/dev.toml");
    assert_eq!(document["assets_dir"]["origin"], "env");
    assert_eq!(document["assets_dir"]["exists"], false);
}

#[test]
fn test_config_paths_shows_the_state_dir_of_the_instance_without_a_compositor() {
    let document = paths_json(&["config", "paths", "--json"], &[]);
    assert_eq!(document["state_dir"]["origin"], "instance");
    assert!(
        document["state_dir"]["path"]
            .as_str()
            .unwrap()
            .ends_with("/state/cranky/default"),
        "{document}"
    );
    assert_eq!(document["state_dir"]["exists"], false);
}

#[test]
fn test_config_paths_prefers_the_flag_to_the_variable_and_ignores_an_empty_variable() {
    let document = paths_json(
        &["--config", "/etc/flag.toml", "config", "paths", "--json"],
        &[("CRANKY_CONFIG", "/etc/var.toml")],
    );
    assert_eq!(document["config_file"]["origin"], "flag");
    assert_eq!(document["config_file"]["path"], "/etc/flag.toml");

    let document = paths_json(&["config", "paths", "--json"], &[("CRANKY_CONFIG", "")]);
    assert_eq!(document["config_file"]["origin"], "default");
}

#[test]
fn test_the_list_commands_print_json_on_stdout_and_a_table_without_the_flag() {
    for (group, key) in [("module", "modules"), ("style", "styles"), ("lib", "libs")] {
        let output = cranky(&[group, "list", "--json"], &[]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        let document: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(!document[key].as_array().unwrap().is_empty(), "{document}");

        let table = cranky(&[group, "list"], &[]);
        assert_eq!(table.status.code(), Some(0));
        assert!(String::from_utf8_lossy(&table.stdout).starts_with("NAME"));
    }
}

#[test]
fn test_a_group_without_its_command_is_a_usage_error() {
    for group in ["module", "style", "lib", "config"] {
        let output = cranky(&[group], &[]);

        assert_eq!(output.status.code(), Some(2), "{group}");
        assert!(output.stdout.is_empty(), "{group}");
    }
}

#[test]
fn test_a_reload_command_without_a_running_bar_exits_3_without_panicking() {
    for group in ["module", "style"] {
        let output = cranky(&[group, "reload"], &[("CRANKY_INSTANCE", "nobody")]);

        assert_eq!(
            output.status.code(),
            Some(3),
            "{group}: {}",
            stderr(&output)
        );
        assert!(!stderr(&output).contains("panicked"), "{}", stderr(&output));
    }
}

#[cfg(test)]
/// Runs `cranky` with `args` in the existing `home`, with no Wayland session and no bar.
fn cranky_in(home: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cranky"))
        .args(args)
        .env_clear()
        .env("HOME", home)
        .env("XDG_RUNTIME_DIR", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .output()
        .unwrap()
}

#[cfg(test)]
/// A new empty `HOME` for `cranky_in`.
fn new_home() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let home = std::env::temp_dir().join(format!("cranky-eject-{}-{sequence}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    home
}

#[test]
fn test_eject_writes_without_a_session_and_refuses_to_overwrite() {
    let home = new_home();
    let script = home.join("config/cranky/modules/clock.lua");

    let first = cranky_in(&home, &["module", "eject", "clock"]);
    let again = cranky_in(&home, &["module", "eject", "clock"]);
    let forced = cranky_in(&home, &["module", "eject", "clock", "--force"]);
    std::fs::remove_dir_all(&home).unwrap();

    assert_eq!(first.status.code(), Some(0), "{}", stderr(&first));
    assert_eq!(
        String::from_utf8_lossy(&first.stdout),
        format!("{}\n", script.display())
    );
    assert_eq!(again.status.code(), Some(1));
    assert!(stderr(&again).contains("--force"), "{}", stderr(&again));
    assert_eq!(forced.status.code(), Some(0));
}

#[test]
fn test_ejecting_an_unknown_name_exits_1_and_lists_the_valid_names() {
    let home = new_home();

    let unknown = cranky_in(&home, &["style", "eject", "nope"]);
    let written = home.join("config").exists();
    std::fs::remove_dir_all(&home).unwrap();

    assert_eq!(unknown.status.code(), Some(1));
    assert!(
        stderr(&unknown).contains("valid names"),
        "{}",
        stderr(&unknown)
    );
    assert!(!written);
}

#[test]
fn test_config_eject_writes_the_file_the_config_option_names() {
    let home = new_home();
    let target = home.join("elsewhere/mine.toml");

    let ejected = cranky_in(
        &home,
        &["config", "eject", "--config", target.to_str().unwrap()],
    );
    let text = std::fs::read_to_string(&target).unwrap_or_default();
    std::fs::remove_dir_all(&home).unwrap();

    assert_eq!(ejected.status.code(), Some(0), "{}", stderr(&ejected));
    assert!(text.contains("[root]"), "{text}");
}

#[cfg(test)]
/// Runs `cranky config check` on a copy of `examples/drawer/<language>` in the config directory.
fn check_drawer_example(language: &str) -> Output {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/drawer")
        .join(language);
    let home =
        std::env::temp_dir().join(format!("cranky-drawer-{language}-{}", std::process::id()));
    let config = home.join("config/cranky");
    std::fs::create_dir_all(&config).unwrap();
    let copied = Command::new("cp")
        .arg("-r")
        .arg(source.join("."))
        .arg(&config)
        .status()
        .unwrap();
    assert!(copied.success());
    let output = Command::new(env!("CARGO_BIN_EXE_cranky"))
        .args(["config", "check"])
        .env_clear()
        .env("HOME", &home)
        .env("XDG_RUNTIME_DIR", &home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .output()
        .unwrap();
    std::fs::remove_dir_all(&home).unwrap();
    output
}

#[test]
fn test_config_check_accepts_the_lua_drawer_example() {
    let output = check_drawer_example("lua");

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
}

#[test]
fn test_config_check_accepts_the_rhai_drawer_example() {
    let output = check_drawer_example("rhai");

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
}

#[cfg(test)]
/// Runs `cranky` on an invalid `config.toml` in a throwaway home and returns its output with the
/// text of the log files it wrote there.
fn failed_boot_with_log() -> (Output, String) {
    let home = std::env::temp_dir().join(format!("cranky-log-test-{}", std::process::id()));
    let config = home.join("config/cranky");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join("config.toml"), "this is = = not toml").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cranky"))
        .env_clear()
        .env("HOME", &home)
        .env("XDG_RUNTIME_DIR", &home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_STATE_HOME", home.join("state"))
        .output()
        .unwrap();
    let log = std::fs::read_dir(home.join("state/cranky/default"))
        .unwrap()
        .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect::<String>();
    std::fs::remove_dir_all(&home).unwrap();
    (output, log)
}

#[test]
fn test_a_boot_failure_reaches_stderr_and_cranky_log_with_its_causes() {
    let (output, log) = failed_boot_with_log();

    assert_eq!(output.status.code(), Some(1));
    let message = stderr(&output);
    let reason = message
        .trim()
        .strip_prefix("Error: ")
        .unwrap_or_else(|| panic!("not an error line: {message}"));
    assert!(reason.contains("TOML"), "{message}");
    assert!(log.contains("Cranky failed"), "{log}");
    assert!(log.contains(reason), "{log}");
}

#[cfg(test)]
/// The "Quick-actions panel" recipe of `docs/bars.md`, built-ins only.
const QUICK_ACTIONS_RECIPE: &str = r#"
[surface.main]
height = 40
exclusive = true

[surface.main.options]
left = ["workspace"]
center = ["clock"]
right = ["drawer_toggle"]

[surface.drawer]
module = "quick_actions"
anchor = "right"
width = "auto"
height = "fill"
margin = { top = 48, right = 8, bottom = 8, left = 0 }
layer = "overlay"
visible = false
dismiss = ["click_outside"]

[surface.drawer.animation]
kind = "slide_fade"
duration_ms = 180
easing = "ease_out"
"#;

#[test]
fn test_config_check_accepts_the_quick_actions_recipe() {
    let home = new_home();
    let config = home.join("config/cranky");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join("config.toml"), QUICK_ACTIONS_RECIPE).unwrap();
    let documented = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/bars.md"));

    let output = cranky_in(&home, &["config", "check"]);
    std::fs::remove_dir_all(&home).unwrap();

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(
        documented.contains(QUICK_ACTIONS_RECIPE.trim()),
        "the recipe moved"
    );
}

#[test]
fn test_config_migrate_writes_surfaces_that_config_check_takes_without_a_note() {
    let home = new_home();
    let config = home.join("config/cranky/config.toml");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    let written = "[bar.main]\nsize = 40\n\n[bar.side]\nedge = \"left\"\nvisible = false\n";
    std::fs::write(&config, written).unwrap();

    let migrated = cranky_in(&home, &["config", "migrate", "--write"]);
    let checked = cranky_in(&home, &["config", "check"]);
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::remove_dir_all(&home).unwrap();

    assert_eq!(migrated.status.code(), Some(0), "{}", stderr(&migrated));
    assert!(text.contains("[surface.main]"), "{text}");
    assert!(!text.contains("[bar."), "{text}");
    let said = String::from_utf8_lossy(&checked.stdout).into_owned() + &stderr(&checked);
    assert_eq!(checked.status.code(), Some(0), "{said}");
    assert!(!said.contains("deprecated"), "{said}");
}
