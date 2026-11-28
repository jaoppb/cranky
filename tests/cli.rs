//! The command line of the `cranky` binary, run as a process: the options and variables that
//! choose the configuration file, before anything reaches Wayland.
//!
//! A config file that does not exist stops the boot at the configuration, so these cases need no
//! compositor and the message names the path that won.

use std::path::PathBuf;
use std::process::{Command, Output};

/// Runs `cranky` with `args` and, when set, `CRANKY_CONFIG`, in a throwaway `HOME`.
fn cranky(args: &[&str], config_variable: Option<&str>) -> Output {
    let home = std::env::temp_dir().join(format!("cranky-cli-test-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_cranky"));
    command
        .args(args)
        .env_clear()
        .env("HOME", &home)
        .env("XDG_RUNTIME_DIR", &home)
        .env("XDG_CONFIG_HOME", home.join("config"));
    if let Some(value) = config_variable {
        command.env("CRANKY_CONFIG", value);
    }
    command.output().unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn test_the_flag_wins_over_the_variable() {
    let output = cranky(
        &["--config", "/nonexistent/flag.toml"],
        Some("/nonexistent/variable.toml"),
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
    let output = cranky(&[], Some("/nonexistent/variable.toml"));

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("/nonexistent/variable.toml"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_the_flag_is_valid_after_the_command() {
    let output = cranky(&["run", "--config", "/nonexistent/flag.toml"], None);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("/nonexistent/flag.toml"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_an_explicit_file_that_does_not_exist_is_an_error_not_the_default_config() {
    let output = cranky(&["--config", "/nonexistent/config.toml"], None);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        !stderr(&output).contains("DisplayServer"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_an_empty_variable_falls_through_to_the_xdg_location() {
    // The XDG file is missing too, so the bundled default loads and the boot reaches Wayland.
    let output = cranky(&[], Some(""));

    assert!(
        stderr(&output).contains("DisplayServer"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_a_relative_flag_is_made_absolute() {
    let output = cranky(&["--config", "relative/config.toml"], None);

    let message = stderr(&output);
    let expected: PathBuf = std::env::current_dir()
        .unwrap()
        .join("relative/config.toml");
    assert!(message.contains(expected.to_str().unwrap()), "{message}");
}

#[test]
fn test_an_invalid_instance_is_a_usage_error() {
    let output = cranky(&["--instance", "a/b"], None);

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
        let output = cranky(&[flag], None);
        assert_eq!(output.status.code(), Some(0), "{flag}");
        assert!(!output.stdout.is_empty(), "{flag}");
    }
}
